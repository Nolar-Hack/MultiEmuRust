//! Processeur vidéo 315-5124 (première Master System) et 315-5246 (Master
//! System II, Game Gear).

use emu_core::persist;

pub const LINE: u32 = 684;
/// Approximation des couleurs du TMS9918 pour ses anciens modes.
const TMS: [u16; 16] = [
    0x00, 0x00, 0x08, 0x0C, 0x10, 0x30, 0x01, 0x3C, 0x02, 0x03, 0x05, 0x0F, 0x04, 0x33, 0x15, 0x3F,
];

#[derive(Clone, Copy, Default)]
struct Object { x: i32, y: i32, pattern: u16, color: u8 }
persist!(Object { x, y, pattern, color });

/// Réglages d'affichage, hors de l'état de la console.
pub struct View { pub background: bool, pub sprites: bool, pub sprite_limit: bool }

pub struct Vdp {
    pub vram: Vec<u8>,
    cram: [u16; 32],
    regs: [u8; 16],
    code: u8,
    addr: u16,
    second: bool,
    buffer: u8,
    cram_latch: u8,
    /// Position dans la ligne, en demi-pixels.
    h: u32,
    pub line: u32,
    h_latch: u32,
    line_counter: u8,
    line_irq: bool,
    frame_irq: bool,
    overflow: bool,
    overflow_index: u8,
    collision: bool,
    scroll: [u8; 2],
    objects: [Object; 64],
    count: usize,

    // Fixés à la création ou par les réglages.
    pub gg: bool,
    pub pal: bool,
    /// Première révision : pas de modes hauts, masque sur la table des motifs.
    pub first_revision: bool,
    pub view: View,
    /// Couleurs brutes, 256 colonnes sur 240 lignes.
    pub pixels: Vec<u16>,
    /// Décor seul, `HIDDEN` hors du décor, et défilement de chaque ligne.
    pub scenery: Vec<u16>,
    pub scrolls: [[i32; 2]; 240],
    pub frame_done: bool,
}
pub const HIDDEN: u16 = 0xFFFF;
persist!(Vdp {
    vram, cram, regs, code, addr, second, buffer, cram_latch, h, line, h_latch, line_counter, line_irq,
    frame_irq, overflow, overflow_index, collision, scroll, objects, count,
});

impl Vdp {
    pub fn new(gg: bool) -> Self {
        let mut regs = [0; 16];
        regs[10] = 0xFF;
        Self {
            vram: vec![0; 0x4000], cram: [0; 32], regs, code: 0, addr: 0, second: false, buffer: 0,
            cram_latch: 0, h: 0, line: 0, h_latch: 0, line_counter: 0xFF, line_irq: false, frame_irq: false,
            overflow: false, overflow_index: 31, collision: false, scroll: [0; 2],
            objects: [Object::default(); 64], count: 0, gg, pal: false, first_revision: false,
            view: View { background: true, sprites: true, sprite_limit: true },
            pixels: vec![0; 256 * 240], scenery: vec![HIDDEN; 256 * 240], scrolls: [[0; 2]; 240], frame_done: false,
        }
    }

    fn mode(&self) -> u8 {
        let (a, b) = (self.regs[0], self.regs[1]);
        b >> 4 & 1 | a & 2 | b >> 1 & 4 | a << 1 & 8
    }
    fn shown(&self) -> bool {
        self.regs[1] & 0x40 != 0
    }
    pub fn height(&self) -> u32 {
        match self.mode() {
            _ if self.first_revision => 192,
            0b1011 => 224,
            0b1110 => 240,
            _ => 192,
        }
    }
    pub fn irq(&self) -> bool {
        self.line_irq && self.regs[0] & 0x10 != 0 || self.frame_irq && self.regs[1] & 0x20 != 0
    }

    pub fn step(&mut self, mut clocks: u32) {
        while clocks > 0 {
            if self.h == 0 {
                self.start_line();
            }
            let n = clocks.min(LINE - self.h);
            let next = self.h + n;
            if self.line < self.height() {
                // Le pixel x sort au début de sa paire de cycles.
                for x in self.h.div_ceil(2)..next.div_ceil(2).min(256) {
                    self.pixel(x as i32);
                }
            }
            clocks -= n;
            self.h = next;
            if next == LINE {
                self.h = 0;
                self.frame_done |= self.line == 240;
                self.line = (self.line + 1) % if self.pal { 313 } else { 262 };
            }
        }
    }

    fn start_line(&mut self) {
        let height = self.height();
        if self.line <= height {
            self.line_counter = self.line_counter.wrapping_sub(1);
            if self.line_counter == 0xFF {
                self.line_counter = self.regs[10];
                self.line_irq = true;
            }
        } else {
            self.line_counter = self.regs[10];
        }
        if self.line == height + 1 {
            self.frame_irq = true;
        }
        if self.line < height {
            self.scroll = [self.regs[8], self.regs[9]];
            // Les deux premières rangées peuvent rester fixes : ce n'est alors plus le même décor.
            let fixed = self.regs[0] & 0x40 != 0 && self.line < 16;
            self.scrolls[self.line as usize] = [if fixed { -1 } else { (256 - self.scroll[0] as i32) & 255 }, self.scroll[1] as i32];
            self.find_sprites();
        }
    }

    /// Place des sprites, sur l'image entière.
    pub fn list(&self, out: &mut Vec<emu_core::Sprite>) {
        let mode4 = self.mode() & 8 != 0;
        let (wide, tall) = (8 << (self.regs[1] & 1), 8 << (self.regs[1] & 1) << (self.regs[1] >> 1 & 1));
        let base = if mode4 { (self.regs[5] as usize & 0x7E) << 7 } else { (self.regs[5] as usize & 0x7F) << 7 };
        for i in 0..if mode4 { 64 } else { 32 } {
            let v = |a: usize| self.vram[(base + a) & 0x3FFF] as i32;
            let (y, x) = if mode4 { (v(i), v(0x80 + i * 2) - (self.regs[0] & 8) as i32) } else { (v(i * 4), v(i * 4 + 1) - (v(i * 4 + 3) >> 7) * 32) };
            if y == 0xD0 && (!mode4 || self.height() == 192) {
                break;
            }
            let y = if y >= if mode4 { 0xF0 } else { 0xE0 } { y - 256 } else { y };
            // Hors du mode 4, la grande taille double aussi la largeur.
            let large = self.regs[1] as usize >> 1 & 1;
            let (from, len) = if mode4 {
                ((v(0x81 + i * 2) as usize & !large | (self.regs[6] as usize & 4) << 6) * 32, 32 << large)
            } else {
                ((self.regs[6] as usize & 7) << 11 | (v(i * 4 + 2) as usize & !(large * 3)) << 3, 8 << large * 2)
            };
            let look = emu_core::look((0..len).map(|n| self.vram[from + n & 0x3FFF]));
            out.push([x, y + 1, if mode4 { wide } else { tall }, tall, look]);
        }
    }

    fn find_sprites(&mut self) {
        self.count = 0;
        let mode4 = self.mode() & 8 != 0;
        let (zoom, large) = (self.regs[1] & 1, self.regs[1] >> 1 & 1);
        let tall = 8 << zoom << large;
        let (total, max) = if mode4 { (64, 8) } else { (32, 4) };
        let base = if mode4 { (self.regs[5] as usize & 0x7E) << 7 } else { (self.regs[5] as usize & 0x7F) << 7 };
        for i in 0..total {
            let v = |a: usize| self.vram[(base + a) & 0x3FFF];
            let mut o = if mode4 {
                Object { y: v(i) as i32, x: v(0x80 + i * 2) as i32, pattern: v(0x81 + i * 2) as u16, color: 0 }
            } else {
                let c = v(i * 4 + 3);
                let early = if c & 0x80 != 0 { 32 } else { 0 };
                Object { y: v(i * 4) as i32, x: v(i * 4 + 1) as i32 - early, pattern: v(i * 4 + 2) as u16, color: c & 15 }
            };
            if o.y == 0xD0 && (!mode4 || self.height() == 192) {
                break;
            }
            if o.y >= if mode4 { 0xF0 } else { 0xE0 } {
                o.y -= 256;
            }
            o.y += 1;
            if mode4 && self.regs[0] & 8 != 0 {
                o.x -= 8;
            }
            if !(o.y..o.y + tall).contains(&(self.line as i32)) {
                continue;
            }
            if large != 0 {
                o.pattern &= if mode4 { !1 } else { !3 };
            }
            if self.count >= max {
                if !self.overflow {
                    (self.overflow, self.overflow_index) = (true, i as u8 & 31);
                }
                if self.view.sprite_limit {
                    break;
                }
            }
            self.objects[self.count] = o;
            self.count += 1;
        }
    }

    fn pixel(&mut self, x: i32) {
        let mode4 = self.mode() & 8 != 0;
        let (bg, priority) = match self.mode() {
            0 | 2 => (self.old_background(x as usize), false),
            m if m & 8 != 0 && m != 9 && m != 13 => self.background(x as usize),
            _ => (0, false),
        };
        let sprite = if mode4 || matches!(self.mode(), 0 | 2) { self.sprite(x, mode4) } else { 0 };
        let mut index = 16 | self.regs[7] & 15;
        if self.shown() && (self.regs[0] & 0x20 == 0 || x >= 8) {
            if sprite != 0 && !priority && self.view.sprites {
                index = 16 | sprite;
            } else if self.view.background {
                index = bg;
            }
            // Dans les anciens modes, la couleur 0 laisse voir le fond uni.
            if !mode4 && index & 15 == 0 {
                index = self.regs[7] & 15;
            }
        }
        let shown = mode4 && self.shown() && (self.regs[0] & 0x20 == 0 || x >= 8) && x >= (self.scroll[0] & 7) as i32
            && (self.regs[0] & 0x80 == 0 || x < 192);
        self.scenery[self.line as usize * 256 + x as usize] = if shown { self.cram[bg as usize] } else { HIDDEN };
        let c = if mode4 { self.cram[index as usize] } else { TMS[index as usize & 15] };
        self.pixels[self.line as usize * 256 + x as usize] = if self.gg && !mode4 {
            // Deux bits par couleur étendus à quatre.
            (0..3).map(|i| (c >> (i * 2) & 3) * 5 << (i * 4)).sum()
        } else {
            c
        };
    }

    fn old_background(&self, x: usize) -> u8 {
        let y = self.line as usize;
        let r = |i: usize| self.regs[i] as usize;
        let name = self.vram[(r(2) & 15) << 10 | y >> 3 << 5 | x >> 3] as usize;
        let (pattern, color) = if self.mode() == 0 {
            ((r(4) & 7) << 11 | name << 3 | y & 7, r(3) << 6 | name >> 3)
        } else {
            let third = y >> 6 & (r(4) & 3);
            let a = third << 11 | name << 3 | y & 7;
            ((r(4) & 4) << 11 | a, (r(3) & 0x80) << 6 | a)
        };
        let c = self.vram[color & 0x3FFF];
        if self.vram[pattern & 0x3FFF] >> (7 - (x & 7)) & 1 != 0 { c >> 4 } else { c & 15 }
    }

    fn background(&self, x: usize) -> (u8, bool) {
        let [hs, vs] = self.scroll.map(|v| v as usize);
        if x < hs & 7 {
            return (0, false);
        }
        let mut y = self.line as usize;
        let mut x = x;
        if self.regs[0] & 0x40 == 0 || y >= 16 {
            x = x.wrapping_sub(hs) & 0xFF;
        }
        if self.regs[0] & 0x80 == 0 || x <= 191 {
            y += vs;
        }
        let table = self.regs[2] as usize;
        let mut a = if self.height() == 192 {
            y %= 224;
            let a = (table & 14) << 10 | y >> 3 << 6 | x >> 3 << 1;
            if self.first_revision && table & 1 == 0 { a & !0x400 } else { a }
        } else {
            y %= 256;
            ((table & 12) << 10 | 0x700) + (y >> 3 << 6 | x >> 3 << 1)
        };
        a &= 0x3FFF;
        let tile = u16::from_le_bytes([self.vram[a], self.vram[a + 1]]);
        let (fx, fy) = (if tile & 0x200 != 0 { 7 } else { 0 }, if tile & 0x400 != 0 { 7 } else { 0 });
        let c = self.tile_pixel(tile & 0x1FF, (x & 7) ^ fx, (y & 7) ^ fy);
        ((tile >> 7) as u8 & 16 | c, tile & 0x1000 != 0 && c != 0)
    }

    fn tile_pixel(&self, tile: u16, x: usize, y: usize) -> u8 {
        let a = tile as usize * 32 + y * 4;
        (0..4).map(|p| (self.vram[a + p] >> (7 - x) & 1) << p).sum()
    }

    fn sprite(&mut self, x: i32, mode4: bool) -> u8 {
        let (zoom, large) = (self.regs[1] & 1, self.regs[1] >> 1 & 1);
        let wide = if mode4 { 8 << zoom } else { 8 << zoom << large };
        let mut found = 0;
        for i in 0..self.count {
            let o = self.objects[i];
            if !(o.x..o.x + wide).contains(&x) {
                continue;
            }
            let (sx, sy) = ((x - o.x) as usize >> zoom, (self.line as i32 - o.y) as usize >> zoom);
            let c = if mode4 {
                let tile = o.pattern + (sy >> 3) as u16 | (self.regs[6] as u16 & 4) << 6;
                self.tile_pixel(tile & 0x1FF, sx, sy & 7)
            } else {
                let a = ((o.pattern as usize) << 3) + (sx >> 3 << 4) + sy;
                let on = self.vram[(self.regs[6] as usize & 7) << 11 | a & 0x7FF] >> (7 - (sx & 7)) & 1 != 0;
                if on { o.color } else { 0 }
            };
            if c == 0 {
                continue;
            }
            if found != 0 {
                self.collision |= self.shown();
                break;
            }
            found = c;
        }
        found
    }

    // --- Ports ---

    pub fn v_counter(&self) -> u8 {
        let l = self.line;
        let (last, skip) = match (self.pal, self.height()) {
            (false, 192) => (218, 6),
            (false, 224) => (234, 6),
            (false, _) => (511, 0),
            (true, 192) => (242, 57),
            (true, 224) => (258, 57),
            (true, _) => (266, 56),
        };
        (if l <= last { l } else { l - skip }) as u8
    }
    pub fn h_counter(&self) -> u8 {
        (if self.h_latch >= 592 { self.h_latch + 340 } else { self.h_latch } >> 2) as u8
    }
    pub fn latch_h(&mut self) {
        self.h_latch = self.h;
    }
    /// Le faisceau vient-il de passer devant le pistolet ? Le capteur couvre
    /// quelques lignes et reste actif un moment après le passage.
    pub fn beam_near(&self, x: i32, y: i32) -> bool {
        // Retard du capteur, mesuré avec Gangster Town : 32 pixels.
        let dx = self.h as i32 - (x + 32) * 2;
        self.line < self.height() && (self.line as i32 - y).abs() <= 5 && (0..120).contains(&dx)
    }
    fn advance(&mut self) {
        self.addr = (self.addr + 1) & 0x3FFF;
    }

    pub fn read_data(&mut self) -> u8 {
        self.second = false;
        let v = std::mem::replace(&mut self.buffer, self.vram[self.addr as usize]);
        self.advance();
        v
    }
    pub fn read_status(&mut self) -> u8 {
        self.second = false;
        let v = self.overflow_index | (self.collision as u8) << 5 | (self.overflow as u8) << 6 | (self.frame_irq as u8) << 7;
        self.overflow_index = 31;
        (self.collision, self.overflow, self.frame_irq, self.line_irq) = (false, false, false, false);
        v
    }
    pub fn write_data(&mut self, v: u8) {
        self.second = false;
        self.buffer = v;
        let a = self.addr as usize;
        match (self.code, self.gg) {
            (0..=2, _) => self.vram[a] = v,
            (_, false) => self.cram[a & 31] = v as u16 & 0x3F,
            (_, true) if a & 1 == 0 => self.cram_latch = v,
            (_, true) => self.cram[a >> 1 & 31] = (v as u16 & 15) << 8 | self.cram_latch as u16,
        }
        self.advance();
    }
    pub fn write_control(&mut self, v: u8) {
        self.second = !self.second;
        if self.second {
            self.addr = self.addr & 0x3F00 | v as u16;
            return;
        }
        self.addr = self.addr & 0xFF | (v as u16 & 0x3F) << 8;
        self.code = v >> 6;
        match self.code {
            0 => {
                self.buffer = self.vram[self.addr as usize];
                self.advance();
            }
            2 => {
                self.regs[(v & 15) as usize] = self.addr as u8;
                self.line_irq &= self.regs[0] & 0x10 != 0;
                self.frame_irq &= self.regs[1] & 0x20 != 0;
            }
            _ => {}
        }
    }
}
