//! Image : quatre fonds, dont deux qui tournent, sprites, fenêtres et mélanges.

use emu_core::persist;

pub const W: usize = 240;
pub const H: usize = 160;
/// Rien à cet endroit d'un fond.
pub const HIDDEN: u16 = 0x8000;
const DIRECT: u16 = 0x4000;

#[derive(Clone, Copy)]
pub struct View {
    pub layers: [bool; 5],
    pub sprite_limit: bool,
    pub blending: bool,
    pub windows: bool,
    pub mosaic: bool,
}
impl Default for View {
    fn default() -> Self {
        Self { layers: [true; 5], sprite_limit: true, blending: true, windows: true, mosaic: true }
    }
}

#[derive(Clone, Copy, Default)]
struct Dot {
    color: u8,
    priority: u8,
    shown: bool,
    mosaic: bool,
    clear: bool,
    window: bool,
}
persist!(Dot { color, priority, shown, mosaic, clear, window });

pub struct Ppu {
    pub vram: Vec<u8>,
    pub pram: Vec<u16>,
    pub oam: Vec<u16>,
    regs: Vec<u8>,
    /// Un fond n'apparaît que trois lignes après avoir été allumé.
    on: [u8; 4],
    dark: [bool; 4],
    stopped: bool,
    /// Point de départ des fonds tournés : prochaine ligne, puis ligne en cours avec la mosaïque.
    point: [[i32; 2]; 2],
    held: [[i32; 2]; 2],
    row: [u32; 4],
    obj_row: u32,
    obj_step: u32,
    inside: [bool; 2],
    across: [bool; 2],
    sprites: Vec<Dot>,

    lines: [Vec<u16>; 4],
    direct: bool,
    window: Vec<u8>,
    pub view: View,
    /// Image et fonds, en couleurs de la console.
    pub image: Vec<u16>,
    pub planes: [Vec<u16>; 4],
    pub scrolls: [Vec<[i32; 2]>; 4],
    /// Les sprites étaient-ils affichés à cette ligne ? Bien des jeux les coupent
    /// avant leur barre d'état, en bas : la fin de l'image ne dit rien.
    objects_on: [bool; H],
    /// Fonds tournés : point du terrain au milieu de l'écran, et s'il l'est vraiment.
    pub focus: [[i32; 2]; 2],
    pub turned: [bool; 2],
}
persist!(Ppu { vram, pram, oam, regs, on, dark, stopped, point, held, row, obj_row, obj_step, inside, across, sprites });

const SIZES: [[(u32, u32); 4]; 4] = [
    [(8, 8), (16, 16), (32, 32), (64, 64)],
    [(16, 8), (32, 8), (32, 16), (64, 32)],
    [(8, 16), (8, 32), (16, 32), (32, 64)],
    [(8, 8); 4],
];

impl Ppu {
    pub fn new() -> Self {
        Self {
            vram: vec![0; 0x1_8000], pram: vec![0; 512], oam: vec![0; 512], regs: vec![0; 0x58], on: [0; 4], dark: [false; 4], stopped: false,
            point: [[0; 2]; 2], held: [[0; 2]; 2], row: [0; 4], obj_row: 0, obj_step: 0, inside: [false; 2], across: [false; 2],
            sprites: vec![Dot::default(); 512], lines: std::array::from_fn(|_| vec![HIDDEN; W]), direct: false, window: vec![0x3F; W], view: View::default(),
            image: vec![0; W * H], planes: std::array::from_fn(|_| vec![HIDDEN; W * H]), scrolls: std::array::from_fn(|_| vec![[-1; 2]; H]), objects_on: [false; H],
            focus: [[0; 2]; 2], turned: [false; 2],
        }
    }

    fn half(&self, a: usize) -> u32 {
        self.regs[a] as u32 | (self.regs[a + 1] as u32) << 8
    }
    fn signed(&self, a: usize) -> i32 {
        self.half(a) as u16 as i16 as i32
    }
    pub fn mode(&self) -> u8 {
        self.regs[0] & 7
    }
    fn blank(&self) -> bool {
        self.dark[0] || self.stopped
    }
    /// Le dessin lit-il les palettes en ce moment ?
    pub fn busy(&self) -> bool {
        !self.blank() && !matches!(self.mode(), 3 | 5)
    }

    pub fn read(&self, a: u32) -> Option<u8> {
        let mask = match a {
            0 | 1 | 8 | 0xA | 0xC..=0xF | 0x50 => 0xFF,
            2 => 1,
            3 => 0,
            9 | 0xB => 0xDF,
            0x48..=0x4B | 0x51 => 0x3F,
            0x52 | 0x53 => 0x1F,
            _ => return None,
        };
        Some(self.regs[a as usize] & mask)
    }
    pub fn write(&mut self, a: u32, v: u8) {
        self.regs[a as usize] = v;
        match a {
            0 => {
                let off = v & 0x80 != 0;
                self.dark = self.dark.map(|d| d || off);
                self.dark[3] = off;
            }
            1 => {
                self.on = self.on.map(|o| o & v & 31);
                self.on[3] = v & 31;
            }
            0x28..=0x2F | 0x38..=0x3F => {
                let (i, axis) = ((a >> 4 & 1) as usize, (a >> 2 & 1) as usize);
                self.point[i][axis] = self.origin(i, axis);
            }
            _ => {}
        }
    }
    fn origin(&self, i: usize, axis: usize) -> i32 {
        let a = 0x28 + i * 16 + axis * 4;
        ((self.half(a) | self.half(a + 2) << 16) << 4) as i32 >> 4
    }

    fn vram_at(a: u32) -> usize {
        (a & if a & 0x1_0000 != 0 { 0x1_7FFE } else { 0xFFFE }) as usize
    }
    fn hole(&self, a: u32) -> bool {
        self.mode() >= 3 && a & 0x1_C000 == 0x1_8000
    }
    pub fn read_vram(&self, a: u32) -> u16 {
        let i = Self::vram_at(a);
        if self.hole(a) { 0 } else { u16::from_le_bytes([self.vram[i], self.vram[i + 1]]) }
    }
    pub fn write_vram(&mut self, a: u32, v: u16) {
        if !self.hole(a) {
            self.vram[Self::vram_at(a)..][..2].copy_from_slice(&v.to_le_bytes());
        }
    }
    pub fn write_vram_byte(&mut self, a: u32, v: u8) {
        // La partie des sprites ignore les octets isolés.
        let i = Self::vram_at(a);
        if i < if self.mode() <= 2 { 0x1_0000 } else { 0x1_4000 } {
            self.write_vram(a, v as u16 * 0x101);
        }
    }

    pub fn start_line(&mut self, y: u32, stopped: bool) {
        self.stopped = stopped;
        self.dark.copy_within(1.., 0);
        self.on.copy_within(1.., 0);
        if y == 0 {
            self.point = std::array::from_fn(|i| std::array::from_fn(|k| self.origin(i, k)));
        }
        let tall = (self.regs[0x4C] >> 4) as u32 + 1;
        for i in 0..4 {
            let hold = self.regs[8 + i * 2] & 0x40 != 0 && self.view.mosaic && !y.is_multiple_of(tall);
            if !hold {
                self.row[i] = y;
                if i >= 2 {
                    self.held[i - 2] = self.point[i - 2];
                }
            }
        }
        for i in 0..2 {
            for k in 0..2 {
                self.point[i][k] += self.signed(0x22 + i * 16 + k * 4);
            }
            if y == self.regs[0x45 + i * 2] as u32 {
                self.inside[i] = true;
            }
            if y == self.regs[0x44 + i * 2] as u32 {
                self.inside[i] = false;
            }
        }
    }

    pub fn draw_line(&mut self, y: u32) {
        if y < 160 {
            self.redraw(y, 0, false);
        }
        let next = (y + 1) % 228;
        if next < 160 {
            self.draw_sprites(next);
        }
    }

    /// Dessine une ligne à partir de la colonne `from`.
    pub fn redraw(&mut self, y: u32, from: usize, colors_only: bool) {
        if from >= W {
            return;
        }
        if !colors_only {
            self.draw_backgrounds(y as usize);
            self.draw_windows(y as usize, from);
        }
        self.mix(y as usize, from);
        if from == 0 || !colors_only {
            self.keep(y as usize);
        }
    }

    fn draw_backgrounds(&mut self, y: usize) {
        let mode = self.mode();
        self.direct = matches!(mode, 3 | 5);
        self.objects_on[y] = !self.blank() && self.on[1] & 16 != 0;
        for i in 0..4 {
            let mut line = std::mem::take(&mut self.lines[i]);
            line.fill(HIDDEN);
            self.scrolls[i][y] = [-1; 2];
            if !self.blank() && self.on[0] >> i & 1 != 0 {
                match (mode, i) {
                    (0, _) | (1, 0 | 1) => self.draw_text(i, y, &mut line),
                    (1, 2) | (2, 2 | 3) => self.draw_turned(i, y, &mut line),
                    (3..=5, 2) => self.draw_bitmap(mode, &mut line),
                    _ => {}
                }
                let wide = (self.regs[0x4C] & 15) as usize + 1;
                if self.regs[8 + i * 2] & 0x40 != 0 && wide > 1 && self.view.mosaic {
                    for x in 0..W {
                        line[x] = line[x - x % wide];
                    }
                }
            }
            self.lines[i] = line;
        }
    }

    pub fn text_size(&self, i: usize) -> [i32; 2] {
        let s = self.regs[9 + i * 2] >> 6;
        if self.is_turned(i) { [128 << s; 2] } else { [256 << (s & 1), 256 << (s >> 1)] }
    }
    pub fn is_turned(&self, i: usize) -> bool {
        matches!((self.mode(), i), (1, 2) | (2, 2 | 3))
    }

    fn draw_text(&mut self, i: usize, y: usize, line: &mut [u16]) {
        let c = self.half(8 + i * 2);
        let (sx, sy) = (self.half(0x10 + i * 4) & 511, self.half(0x12 + i * 4) & 511);
        let size = self.text_size(i);
        self.scrolls[i][y] = [sx as i32 & (size[0] - 1), sy as i32 & (size[1] - 1)];
        let v = self.row[i] + sy;
        let (tiles, map, deep) = ((c >> 2 & 3) << 14, (c >> 8 & 31) << 11, c & 0x80 != 0);
        let mut at = map + ((v >> 3 & 31) << 6);
        if c & 0x8000 != 0 && v & 256 != 0 {
            at += if c & 0x4000 != 0 { 0x1000 } else { 0x800 };
        }
        let mut x = -((sx & 7) as i32);
        let mut column = sx >> 3;
        while x < W as i32 {
            let a = at + ((column & 31) << 1) + if c & 0x4000 != 0 && column & 32 != 0 { 0x800 } else { 0 };
            column += 1;
            let here = x;
            x += 8;
            if a >= 0x1_0000 {
                continue;
            }
            let t = u16::from_le_bytes([self.vram[a as usize], self.vram[a as usize + 1]]) as u32;
            let py = if t & 0x800 != 0 { 7 - (v & 7) } else { v & 7 };
            let a = (tiles + if deep { (t & 0x3FF) * 64 + py * 8 } else { (t & 0x3FF) * 32 + py * 4 }) as usize;
            if a >= 0x1_0000 {
                continue;
            }
            let flip = if t & 0x400 != 0 { 7 } else { 0 };
            if deep {
                let row = u64::from_le_bytes(self.vram[a..a + 8].try_into().unwrap());
                if row != 0 {
                    for p in 0..8 {
                        let color = (row >> ((p ^ flip) * 8)) as u16 & 0xFF;
                        if color != 0 && let Some(d) = line.get_mut((here + p) as usize) {
                            *d = color;
                        }
                    }
                }
            } else {
                let row = u32::from_le_bytes(self.vram[a..a + 4].try_into().unwrap());
                if row != 0 {
                    let bank = (t >> 12 << 4) as u16;
                    for p in 0..8 {
                        let color = (row >> ((p ^ flip) * 4)) as u16 & 15;
                        if color != 0 && let Some(d) = line.get_mut((here + p) as usize) {
                            *d = bank | color;
                        }
                    }
                }
            }
        }
    }

    /// Un point d'un fond tourné, sans tenir compte de sa répétition.
    pub fn floor(&self, i: usize, x: i32, y: i32) -> u16 {
        let c = self.half(8 + i * 2);
        let size = 128 << (c >> 14);
        let (x, y) = (x & (size - 1), y & (size - 1));
        let a = ((c >> 8 & 31) << 11) as usize + ((y >> 3) * (size >> 3) + (x >> 3)) as usize;
        let a = (((c >> 2 & 3) << 14) + if a < 0x1_0000 { self.vram[a] as u32 * 64 } else { 0 }) as usize + ((y & 7) * 8 + (x & 7)) as usize;
        let color = if a < 0x1_0000 { self.vram[a] as u16 } else { 0 };
        if color == 0 { HIDDEN } else { color }
    }
    fn draw_turned(&mut self, i: usize, y: usize, line: &mut [u16]) {
        let base = 0x20 + (i - 2) * 16;
        let (dx, dy) = (self.signed(base), self.signed(base + 4));
        let [mut x, mut y0] = self.held[i - 2];
        let wrap = self.regs[9 + i * 2] & 0x20 != 0;
        let size = self.text_size(i)[0];
        if y == H * 3 / 4 {
            self.focus[i - 2] = [x + dx * W as i32 / 2 >> 8, y0 + dy * W as i32 / 2 >> 8];
            self.turned[i - 2] = dx != 256 || dy != 0;
        }
        self.scrolls[i][y] = [x >> 8, y0 >> 8].map(|v| v & (size - 1));
        for d in line.iter_mut() {
            let (px, py) = (x >> 8, y0 >> 8);
            if wrap || (px | py) & !(size - 1) == 0 {
                *d = self.floor(i, px, py);
            }
            x += dx;
            y0 += dy;
        }
    }
    fn draw_bitmap(&mut self, mode: u8, line: &mut [u16]) {
        let (w, h) = if mode == 5 { (160, 128) } else { (240, 160) };
        let base = if mode != 3 && self.regs[0] & 0x10 != 0 { 0xA000 } else { 0 };
        let (dx, dy) = (self.signed(0x20), self.signed(0x24));
        let [mut x, mut y] = self.held[0];
        for d in line.iter_mut() {
            let (px, py) = (x >> 8, y >> 8);
            if (0..w).contains(&px) && (0..h).contains(&py) {
                let at = (py * w + px) as usize;
                *d = if mode == 4 {
                    let c = self.vram[base + at] as u16;
                    if c == 0 { HIDDEN } else { c }
                } else {
                    u16::from_le_bytes([self.vram[base + at * 2], self.vram[base + at * 2 + 1]]) & 0x7FFF
                };
            }
            x += dx;
            y += dy;
        }
    }

    /// Place des sprites affichés.
    pub fn list(&self, out: &mut Vec<emu_core::Sprite>) {
        if self.stopped || self.objects_on.iter().filter(|o| **o).count() < 16 {
            return;
        }
        for o in self.oam.chunks_exact(4).take(128) {
            let (a0, a1) = (o[0] as u32, o[1] as u32);
            let (turned, double) = (a0 & 0x100 != 0, a0 & 0x200 != 0);
            // Éteint, ou simple découpe pour un effet.
            if !turned && double || a0 >> 10 & 3 == 2 {
                continue;
            }
            let (w, h) = SIZES[(a0 >> 14) as usize][(a1 >> 14) as usize];
            let (w, h) = (w as i32, h as i32);
            let edge = if turned && double { 2 } else { 0 };
            let y = (a0 & 0xFF) as i32;
            let y = if y >= 160 { y - 256 } else { y };
            // La rangée du milieu suffit : les coins sont souvent vides.
            let (tile, deep, row, across) = (o[2] as usize & 0x3FF, a0 as usize >> 13 & 1, h as usize / 16, w as usize / 8);
            let from = if self.regs[0] & 0x40 != 0 { tile + (row * across << deep) } else { tile + row * 32 };
            let look = emu_core::look((0..across * 32 << deep).map(|i| self.vram[0x1_0000 + (from * 32 + i & 0x7FFF)]));
            out.push([(((a1 & 511) << 23) as i32 >> 23) + w * edge / 4, y + h * edge / 4, w, h, look]);
        }
    }

    fn draw_sprites(&mut self, y: u32) {
        let tall = (self.regs[0x4D] >> 4) as u32;
        if y == 0 || self.obj_step >= tall {
            (self.obj_step, self.obj_row) = (0, y);
        } else {
            self.obj_step += 1;
        }
        let from = (y as usize & 1) * 256;
        self.sprites[from..from + 256].fill(Dot::default());
        if self.dark[1] || self.stopped || self.on[1] & 16 == 0 {
            return;
        }
        let (linear, bitmap) = (self.regs[0] & 0x40 != 0, matches!(self.mode(), 3..=5));
        let mut left = if !self.view.sprite_limit { i32::MAX } else if self.regs[0] & 0x20 != 0 { 954 } else { 1210 };
        let out = &mut self.sprites[from..from + 256];
        for n in 0..128 {
            let [a0, a1, a2] = [0, 1, 2].map(|k| self.oam[n * 4 + k] as u32);
            let (turned, double) = (a0 & 0x100 != 0, a0 >> 9 & 1);
            left -= 2;
            if left <= 0 {
                break;
            }
            if !turned && double != 0 {
                continue;
            }
            let (w, h) = SIZES[(a0 >> 14) as usize][(a1 >> 14) as usize];
            let area = if turned { double } else { 0 };
            let top = a0 & 0xFF;
            let mut py = y.wrapping_sub(top) & 0xFF;
            if py >= h << area {
                continue;
            }
            let mosaic = a0 & 0x1000 != 0 && self.view.mosaic;
            if mosaic {
                py = if top >= 160 || self.obj_row >= top { self.obj_row.wrapping_sub(top) & 0xFF } else { 0 };
            }
            // Position signée sur neuf bits.
            let x0 = ((a1 & 511) << 23) as i32 >> 23;
            let start = (-x0).max(0) & if turned { !0 } else { !1 };
            let end = (w << area) as i32;
            if start >= end {
                continue;
            }
            let cost = if turned { 10 + (end - start) * 2 } else { end - start };
            let end = if cost > left { start + if turned { (left - 10) / 2 } else { left } } else { end };
            left -= cost;
            let (kind, deep) = (a0 >> 10 & 3, a0 & 0x2000 != 0);
            let (tile, priority, bank) = (a2 & 0x3FF, (a2 >> 10 & 3) as u8, (a2 >> 12 << 4) as u8);
            let matrix = if turned { std::array::from_fn(|k| self.oam[(a1 >> 9 & 31) as usize * 16 + 3 + k * 4] as i16 as i32) } else { [0; 4] };
            let (cx, cy) = ((w << area) as i32 / 2, (h << area) as i32 / 2);
            for px in start..end {
                let bx = x0 + px;
                if bx >= W as i32 {
                    break;
                }
                let (sx, sy) = if turned {
                    let (dx, dy) = (px - cx, py as i32 - cy);
                    ((matrix[0] * dx + matrix[1] * dy >> 8) + w as i32 / 2, (matrix[2] * dx + matrix[3] * dy >> 8) + h as i32 / 2)
                } else {
                    (if a1 & 0x1000 != 0 { w as i32 - 1 - px } else { px }, if a1 & 0x2000 != 0 { h as i32 - 1 - py as i32 } else { py as i32 })
                };
                if bx < 0 || !(0..w as i32).contains(&sx) || !(0..h as i32).contains(&sy) {
                    continue;
                }
                let (sx, sy) = (sx as u32, sy as u32);
                let t = if linear {
                    tile + (((sy >> 3) * (w >> 3) + (sx >> 3)) << deep as u32) & 0x3FF
                } else {
                    ((tile >> 5) + (sy >> 3) & 31) << 5 | tile + ((sx >> 3) << deep as u32) & 31
                };
                let a = (t << 5) + (((sy & 7) * 8 + (sx & 7)) >> !deep as u32);
                let mut color = if bitmap && a < 0x4000 { 0 } else { self.vram[0x1_0000 + (a & 0x7FFF) as usize] };
                if !deep {
                    color = if sx & 1 != 0 { color >> 4 } else { color & 15 };
                }
                let d = &mut out[bx as usize];
                if kind == 2 {
                    d.window |= color != 0;
                } else if kind != 3 && (!d.shown || priority < d.priority) {
                    // Même un point transparent impose sa priorité.
                    (d.priority, d.mosaic) = (priority, mosaic);
                    if color != 0 {
                        (d.shown, d.color, d.clear) = (true, if deep { color } else { bank | color }, kind == 1);
                    }
                }
            }
        }
    }

    fn draw_windows(&mut self, y: usize, from: usize) {
        let r = &self.regs;
        let used = r[1] >> 5;
        if used == 0 || !self.view.windows {
            self.window[from..].fill(0x3F);
            return;
        }
        self.window[from..].fill(r[0x4A] & 0x3F);
        if used & 4 != 0 {
            let line = &self.sprites[(y & 1) * 256..];
            for x in from..W {
                if line[x].window && self.on[0] & 16 != 0 {
                    self.window[x] = r[0x4B] & 0x3F;
                }
            }
        }
        for i in [1, 0] {
            let (x1, x2) = (r[0x41 + i * 2] as usize, r[0x40 + i * 2] as usize);
            // Le bord droit peut manquer : la fenêtre continue alors sur la ligne suivante.
            let mut open = self.across[i];
            if x1 == x2 {
                open = false;
            }
            for x in 0..256 {
                if x == x1 {
                    open = true;
                }
                if x == x2 {
                    open = false;
                }
                if open && self.inside[i] && used >> i & 1 != 0 && (from..W).contains(&x) {
                    self.window[x] = r[0x48 + i] & 0x3F;
                }
            }
            self.across[i] = open;
        }
    }

    /// Superpose les couches et mélange les couleurs.
    fn mix(&mut self, y: usize, from: usize) {
        let out = &mut self.image[y * W..][..W];
        if self.dark[0] || self.stopped {
            out[from..].fill(0x7FFF);
            return;
        }
        let r = &self.regs;
        let mut order = [(0u8, 0usize); 4];
        let mut count = 0;
        for priority in 0..4 {
            for i in 0..4 {
                if self.on[0] >> i & 1 != 0 && self.view.layers[i] && r[8 + i * 2] & 3 == priority {
                    order[count] = (priority, i);
                    count += 1;
                }
            }
        }
        let order = &order[..count];
        let (above, below, effect) = (r[0x50] & 0x3F, r[0x51] & 0x3F, r[0x50] >> 6);
        let [eva, evb, evy] = [0x52, 0x53, 0x54].map(|a| (r[a] & 31).min(16) as u32);
        let sprites = &self.sprites[(y & 1) * 256..][..256];
        let show = self.on[0] & 16 != 0;
        let show_sprites = show && self.view.layers[4];
        let wide = (r[0x4D] & 15) as usize + 1;
        // La deuxième couche ne sert que si deux couleurs peuvent se mélanger.
        let want = if self.view.blending && (effect == 1 || show_sprites && sprites[..W].iter().any(|s| s.clear)) { 2 } else { 1 };
        let mut held = Dot::default();
        let blend = |a: u16, ea: u32, b: u16, eb: u32| {
            [0, 5, 10].iter().fold(0, |v, s| v | ((((a >> s & 31) as u32 * ea + (b >> s & 31) as u32 * eb) >> 4).min(31) as u16) << s)
        };
        for x in 0..W {
            let s = if show_sprites { sprites[x] } else { Dot::default() };
            if wide == 1 || x % wide == 0 || !held.mosaic || !s.mosaic || s.priority < held.priority {
                held = s;
            }
            if x < from {
                continue;
            }
            let active = self.window[x];
            // Deux premières couches visibles : numéro et couleur.
            let mut top = [(5usize, 0u16); 2];
            let mut n = 0;
            let mut sprite = held.shown && active & 16 != 0;
            for &(priority, i) in order {
                if sprite && held.priority <= priority {
                    top[n] = (4, 256 + held.color as u16);
                    n += 1;
                    sprite = false;
                    if n == want {
                        break;
                    }
                }
                let c = self.lines[i][x];
                if c != HIDDEN && active >> i & 1 != 0 {
                    top[n] = (i, if self.direct && i == 2 { c | DIRECT << 1 } else { c });
                    n += 1;
                    if n == want {
                        break;
                    }
                }
            }
            if sprite && n < want {
                top[n] = (4, 256 + held.color as u16);
            }
            let color = |c: u16| if c & 0x8000 != 0 { c & 0x7FFF } else { self.pram[c as usize] & 0x7FFF };
            let (first, second) = (top[0], top[1]);
            let mut c = color(first.1);
            if self.view.blending {
                let under = below >> second.0 & 1 != 0;
                let over = above >> first.0 & 1 != 0;
                if first.0 == 4 && held.clear && under {
                    c = blend(c, eva, color(second.1), evb);
                } else if active & 32 != 0 && over {
                    match effect {
                        1 if under => c = blend(c, eva, color(second.1), evb),
                        2 => c = blend(c, 16 - evy, 0x7FFF, evy),
                        3 => c = blend(c, 16 - evy, 0, evy),
                        _ => {}
                    }
                }
            }
            out[x] = c;
        }
        if r[2] & 1 != 0 {
            // Bit non documenté : le vert de deux points voisins s'échange.
            for p in out.chunks_exact_mut(2) {
                let g = (p[0] ^ p[1]) & 0x3E0;
                (p[0], p[1]) = (p[0] ^ g, p[1] ^ g);
            }
        }
    }

    /// Garde les fonds de la ligne, pour la carte du deuxième écran.
    fn keep(&mut self, y: usize) {
        for i in 0..4 {
            let out = &mut self.planes[i][y * W..][..W];
            for (d, c) in out.iter_mut().zip(&self.lines[i]) {
                *d = if *c == HIDDEN { HIDDEN } else if self.direct { *c } else { self.pram[*c as usize] & 0x7FFF };
            }
        }
    }
    pub fn priority(&self, i: usize) -> u8 {
        self.regs[8 + i * 2] & 3
    }
}
