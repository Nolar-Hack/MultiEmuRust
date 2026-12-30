//! Les deux puces vidéo. Une ligne se dessine d'un trait, ou en plusieurs morceaux
//! quand le jeu change un registre pendant qu'elle s'affiche.

use emu_core::persist;

pub const LINES: usize = 240;
/// Point du décor que rien ne couvre.
pub const HIDDEN: u16 = 0xFFFF;
/// Cycle du premier point affiché d'une ligne.
const LEFT: u32 = 56;

const COL: u8 = 6;

#[derive(Clone, Copy, Default)]
struct Window {
    /// Inversion et activation de chacune des deux fenêtres.
    invert: [bool; 2],
    enable: [bool; 2],
    logic: u8,
    above: bool,
    below: bool,
}
persist!(Window { invert, enable, logic, above, below });

#[derive(Clone, Copy, Default)]
struct Bg {
    large: bool,
    mosaic: bool,
    size: u8,
    map: u16,
    tiles: u16,
    scroll: [u16; 2],
    above: bool,
    below: bool,
    /// Couleurs : 0 pour 4, 1 pour 16, 2 pour 256, 3 pour le mode 7, 4 pour rien.
    depth: u8,
    priority: [u8; 2],
    window: Window,
}
persist!(Bg { large, mosaic, size, map, tiles, scroll, above, below, depth, priority, window });

#[derive(Clone, Copy, Default)]
struct Dot {
    source: u8,
    priority: u8,
    color: u16,
}

#[derive(Clone, Copy)]
pub struct View {
    pub backgrounds: [bool; 4],
    pub sprites: bool,
    pub sprite_limit: bool,
    pub color_math: bool,
    pub windows: bool,
    pub mosaic: bool,
}

pub struct Ppu {
    pub pal: bool,
    // Position du faisceau, tenue par le processeur.
    pub h: u32,
    pub v: u32,
    pub field: bool,
    pub latched: [u16; 2],
    pub pio: bool,

    pub vram: Vec<u16>,
    pub cgram: Vec<u16>,
    pub oam: Vec<u8>,

    mdr: [u8; 2],
    brightness: u8,
    blank: bool,
    oam_base: u16,
    oam_at: u16,
    oam_rotate: bool,
    oam_latch: u8,
    first: u8,
    pub mode: u8,
    bg3_high: bool,
    cg_at: u8,
    cg_high: bool,
    cg_latch: u8,
    cg_current: u8,
    pub interlace: bool,
    pub overscan: bool,
    pseudo: bool,
    extbg: bool,

    vram_at: u16,
    vram_step: u8,
    vram_map: u8,
    vram_high: bool,
    vram_latch: u16,
    scroll_latch: [u8; 2],
    m7_latch: u8,
    counters: bool,
    hv_high: [bool; 2],

    bg: [Bg; 4],
    m7: [u16; 8],
    m7_flip: [bool; 2],
    m7_repeat: u8,
    mosaic: u8,
    mosaic_at: u8,

    obj_tiles: u16,
    obj_name: u16,
    obj_size: u8,
    obj_interlace: bool,
    obj_above: bool,
    obj_below: bool,
    obj_priority: [u8; 4],
    obj_window: Window,
    range_over: bool,
    time_over: bool,

    edges: [u8; 4],
    math_window: Window,
    math_masks: [u8; 2],
    direct: bool,
    blend: bool,
    halve: bool,
    subtract: bool,
    math: [bool; 7],
    fixed: [u8; 3],

    /// Points déjà dessinés sur la ligne.
    done: u32,
    pub view: View,
    objects: [(u8, u8); 256],
    /// Couleur sur quinze bits, luminosité au-dessus. 512 points par ligne et par trame.
    pub pixels: Vec<u32>,
    pub hires: [bool; LINES],
    /// Décor des quatre plans avec son bit de priorité, et défilement de chaque ligne.
    pub planes: [Vec<u16>; 4],
    pub scrolls: [Vec<[i32; 2]>; 4],
    pub modes: [u8; LINES],
    /// Les sprites étaient-ils affichés à cette ligne ? Bien des jeux les coupent
    /// avant leur barre d'état, en bas : la fin de l'image ne dit rien.
    objects_on: [bool; LINES],
    /// Point du grand plan du mode 7 sous les pieds du joueur.
    pub focus: [i32; 2],
}
persist!(Ppu { pal, h, v, field, latched, pio, vram, cgram, oam, mdr, brightness, blank, oam_base, oam_at, oam_rotate, oam_latch, first, mode,
    bg3_high, cg_at, cg_high, cg_latch, cg_current, interlace, overscan, pseudo, extbg, vram_at, vram_step, vram_map, vram_high, vram_latch,
    scroll_latch, m7_latch, counters, hv_high, bg, m7, m7_flip, m7_repeat, mosaic, mosaic_at, obj_tiles, obj_name, obj_size, obj_interlace,
    obj_above, obj_below, obj_priority, obj_window, range_over, time_over, edges, math_window, math_masks, direct, blend, halve, subtract,
    math, fixed, done });

fn bit(v: u8, n: u32) -> bool {
    v >> n & 1 != 0
}
/// Huit points d'un plan, un par octet, le plus à gauche dans l'octet de poids faible.
static SPREAD: [u64; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 2048 {
        t[i >> 3] |= (i as u64 >> 3 >> (7 - (i & 7)) & 1) << ((i & 7) * 8);
        i += 1;
    }
    t
};
fn sign13(v: u16) -> i32 {
    ((v << 3) as i16 >> 3) as i32
}

/// Ligne où se tient d'ordinaire le personnage ou le véhicule en mode 7.
const FEET: u32 = 176;

impl Ppu {
    pub fn new(pal: bool) -> Self {
        let mut p = Self {
            pal, h: 0, v: 0, field: false, latched: [0; 2], pio: true, vram: vec![0; 0x8000], cgram: vec![0; 256], oam: vec![0; 544],
            mdr: [0; 2], brightness: 0, blank: true, oam_base: 0, oam_at: 0, oam_rotate: false, oam_latch: 0, first: 0, mode: 0,
            bg3_high: false, cg_at: 0, cg_high: false, cg_latch: 0, cg_current: 0, interlace: false, overscan: false, pseudo: false,
            extbg: false, vram_at: 0, vram_step: 1, vram_map: 0, vram_high: true, vram_latch: 0, scroll_latch: [0; 2], m7_latch: 0,
            counters: false, hv_high: [false; 2], bg: [Bg::default(); 4], m7: [0; 8], m7_flip: [false; 2], m7_repeat: 0, mosaic: 1,
            mosaic_at: 0, obj_tiles: 0, obj_name: 0, obj_size: 0, obj_interlace: false, obj_above: false, obj_below: false,
            obj_priority: [0; 4], obj_window: Window::default(), range_over: false, time_over: false, edges: [0; 4],
            math_window: Window::default(), math_masks: [0; 2], direct: false, blend: false, halve: false, subtract: false,
            math: [false; 7], fixed: [0; 3], done: 0,
            view: View { backgrounds: [true; 4], sprites: true, sprite_limit: true, color_math: true, windows: true, mosaic: true },
            objects: [(0, 0); 256], pixels: vec![0; 512 * LINES * 2], hires: [false; LINES],
            planes: std::array::from_fn(|_| vec![HIDDEN; 256 * LINES]), scrolls: std::array::from_fn(|_| vec![[-1; 2]; LINES]),
            modes: [0; LINES], objects_on: [false; LINES], focus: [0; 2],
        };
        p.set_mode();
        p
    }

    /// Première ligne du retour vertical.
    pub fn bottom(&self) -> u32 {
        if self.overscan { 240 } else { 225 }
    }
    fn drawing(&self) -> bool {
        !self.blank && self.v < self.bottom()
    }
    fn is_hires(&self) -> bool {
        matches!(self.mode, 5 | 6)
    }

    pub fn latch(&mut self, h: u32, v: u32) {
        self.latched = [h as u16, v as u16];
        self.counters = true;
    }
    /// Point courant de la ligne : deux d'entre eux durent un peu plus longtemps.
    pub fn dot(&self) -> u32 {
        (self.h - ((self.h > 1292) as u32 * 2) - ((self.h > 1310) as u32 * 2)) >> 2
    }

    fn vram_address(&self) -> usize {
        let a = self.vram_at;
        let a = match self.vram_map {
            0 => a,
            1 => a & 0xFF00 | (a & 0x1F) << 3 | a >> 5 & 7,
            2 => a & 0xFE00 | (a & 0x3F) << 3 | a >> 6 & 7,
            _ => a & 0xFC00 | (a & 0x7F) << 3 | a >> 7 & 7,
        };
        a as usize & 0x7FFF
    }
    fn vram_read(&self) -> u16 {
        if self.drawing() { 0 } else { self.vram[self.vram_address()] }
    }
    fn vram_write(&mut self, v: u8, high: bool) {
        if !self.drawing() {
            let a = self.vram_address();
            let w = &mut self.vram[a];
            *w = if high { *w & 0xFF | (v as u16) << 8 } else { *w & 0xFF00 | v as u16 };
        }
        if self.vram_high == high {
            self.vram_at = self.vram_at.wrapping_add(self.vram_step as u16);
        }
    }
    fn oam_index(&self, a: u16) -> usize {
        // Pendant l'affichage, la liste est déjà parcourue par la puce.
        let a = if self.drawing() { 0x218 } else { a };
        if a & 0x200 != 0 { 0x200 | a as usize & 31 } else { a as usize }
    }
    fn cg_index(&self, a: u8) -> usize {
        if self.drawing() && self.v > 0 && (88..1096).contains(&self.h) { self.cg_current as usize } else { a as usize }
    }
    fn oam_restart(&mut self) {
        self.oam_at = self.oam_base;
        self.oam_first();
    }
    fn oam_first(&mut self) {
        self.first = if self.oam_rotate { (self.oam_at >> 2) as u8 & 127 } else { 0 };
    }
    /// Début du retour vertical.
    pub fn vblank(&mut self) {
        if !self.blank {
            self.oam_restart();
        }
    }
    pub fn frame_start(&mut self) {
        (self.range_over, self.time_over) = (false, false);
    }

    pub fn read(&mut self, r: u8, open: u8) -> u8 {
        match r {
            0x04..=0x06 | 0x08..=0x0A | 0x14..=0x16 | 0x18..=0x1A | 0x24..=0x26 | 0x28..=0x2A => return self.mdr[0],
            0x34..=0x36 => {
                let v = self.m7[0] as i16 as i32 * (self.m7[1] >> 8) as i8 as i32;
                self.mdr[0] = (v >> ((r - 0x34) * 8)) as u8;
            }
            0x37 => {
                if self.pio {
                    self.latch(self.dot(), self.v);
                }
                return open;
            }
            0x38 => {
                self.mdr[0] = self.oam[self.oam_index(self.oam_at)];
                self.oam_at = self.oam_at + 1 & 0x3FF;
                self.oam_first();
            }
            0x39 | 0x3A => {
                let high = r == 0x3A;
                self.mdr[0] = self.vram_latch.to_le_bytes()[high as usize];
                if self.vram_high == high {
                    self.vram_latch = self.vram_read();
                    self.vram_at = self.vram_at.wrapping_add(self.vram_step as u16);
                }
            }
            0x3B => {
                let c = self.cgram[self.cg_index(self.cg_at)];
                if self.cg_high {
                    self.mdr[1] = self.mdr[1] & 0x80 | (c >> 8) as u8;
                    self.cg_at = self.cg_at.wrapping_add(1);
                } else {
                    self.mdr[1] = c as u8;
                }
                self.cg_high = !self.cg_high;
                return self.mdr[1];
            }
            0x3C | 0x3D => {
                let i = r as usize - 0x3C;
                let v = self.latched[i];
                self.mdr[1] = if self.hv_high[i] { self.mdr[1] & 0xFE | (v >> 8) as u8 & 1 } else { v as u8 };
                self.hv_high[i] = !self.hv_high[i];
                return self.mdr[1];
            }
            0x3E => self.mdr[0] = self.mdr[0] & 0x10 | 1 | (self.range_over as u8) << 6 | (self.time_over as u8) << 7,
            0x3F => {
                self.hv_high = [false; 2];
                let seen = !self.pio || self.counters;
                if self.pio {
                    self.counters = false;
                }
                self.mdr[1] = self.mdr[1] & 0x20 | 3 | (self.pal as u8) << 4 | (seen as u8) << 6 | (self.field as u8) << 7;
                return self.mdr[1];
            }
            _ => return open,
        }
        self.mdr[0]
    }

    pub fn write(&mut self, r: u8, v: u8) {
        if self.h >= LEFT && !matches!(r, 0x02..=0x04 | 0x15..=0x19 | 0x21) {
            self.draw((self.h - LEFT) / 4);
        }
        let i = r as usize;
        match r {
            0x00 => {
                if self.blank && self.v == self.bottom() {
                    self.oam_restart();
                }
                (self.brightness, self.blank) = (v & 15, bit(v, 7));
            }
            0x01 => (self.obj_tiles, self.obj_name, self.obj_size) = ((v as u16 & 7) << 13, (v as u16 >> 3 & 3) + 1 << 12, v >> 5),
            0x02 => {
                self.oam_base = self.oam_base & 0x200 | (v as u16) << 1;
                self.oam_restart();
            }
            0x03 => {
                self.oam_base = self.oam_base & 0x1FE | (v as u16 & 1) << 9;
                self.oam_rotate = bit(v, 7);
                self.oam_restart();
            }
            0x04 => {
                let a = self.oam_at;
                self.oam_at = a + 1 & 0x3FF;
                if a & 1 == 0 {
                    self.oam_latch = v;
                }
                if a & 0x200 != 0 {
                    let i = self.oam_index(a);
                    self.oam[i] = v;
                } else if a & 1 != 0 {
                    for (a, v) in [(a & !1, self.oam_latch), (a, v)] {
                        let i = self.oam_index(a);
                        self.oam[i] = v;
                    }
                }
                self.oam_first();
            }
            0x05 => {
                (self.mode, self.bg3_high) = (v & 7, bit(v, 3));
                (0..4).for_each(|i| self.bg[i].large = bit(v, 4 + i as u32));
                self.set_mode();
            }
            0x06 => {
                let was = self.bg.iter().any(|b| b.mosaic);
                (0..4).for_each(|i| self.bg[i].mosaic = bit(v, i as u32));
                self.mosaic = (v >> 4) + 1;
                if !was && v & 15 != 0 {
                    self.mosaic_at = self.mosaic + 1;
                }
            }
            0x07..=0x0A => {
                let b = &mut self.bg[i - 7];
                (b.size, b.map) = (v & 3, (v as u16 & 0x7C) << 8);
            }
            0x0B | 0x0C => {
                let b = &mut self.bg[(i - 0x0B) * 2..];
                (b[0].tiles, b[1].tiles) = ((v as u16 & 7) << 12, (v as u16 >> 4 & 7) << 12);
            }
            0x0D..=0x14 => {
                let (n, vertical) = ((i - 0x0D) / 2, (i - 0x0D) & 1);
                if n == 0 {
                    self.m7[6 + vertical] = (v as u16) << 8 | self.m7_latch as u16;
                    self.m7_latch = v;
                }
                let [one, two] = self.scroll_latch.map(|v| v as u16);
                let low = if vertical == 1 { one } else { one & !7 | two & 7 };
                self.bg[n].scroll[vertical] = (v as u16) << 8 | low;
                self.scroll_latch[0] = v;
                if vertical == 0 {
                    self.scroll_latch[1] = v;
                }
            }
            0x15 => (self.vram_step, self.vram_map, self.vram_high) = ([1, 32, 128, 128][i32::from(v & 3) as usize], v >> 2 & 3, bit(v, 7)),
            0x16 | 0x17 => {
                self.vram_at = if r == 0x16 { self.vram_at & 0xFF00 | v as u16 } else { self.vram_at & 0xFF | (v as u16) << 8 };
                self.vram_latch = self.vram_read();
            }
            0x18 | 0x19 => self.vram_write(v, r == 0x19),
            0x1A => (self.m7_flip, self.m7_repeat) = ([bit(v, 0), bit(v, 1)], v >> 6),
            0x1B..=0x20 => {
                self.m7[i - 0x1B] = (v as u16) << 8 | self.m7_latch as u16;
                self.m7_latch = v;
            }
            0x21 => (self.cg_at, self.cg_high) = (v, false),
            0x22 => {
                if self.cg_high {
                    let i = self.cg_index(self.cg_at);
                    self.cgram[i] = (v as u16 & 0x7F) << 8 | self.cg_latch as u16;
                    self.cg_at = self.cg_at.wrapping_add(1);
                } else {
                    self.cg_latch = v;
                }
                self.cg_high = !self.cg_high;
            }
            0x23..=0x25 => {
                for half in 0..2 {
                    let v = v >> (half * 4);
                    let w = match (i - 0x23) * 2 + half {
                        n @ 0..=3 => &mut self.bg[n].window,
                        4 => &mut self.obj_window,
                        _ => &mut self.math_window,
                    };
                    (w.invert, w.enable) = ([bit(v, 0), bit(v, 2)], [bit(v, 1), bit(v, 3)]);
                }
            }
            0x26..=0x29 => self.edges[i - 0x26] = v,
            0x2A => (0..4).for_each(|i| self.bg[i].window.logic = v >> (i * 2) & 3),
            0x2B => (self.obj_window.logic, self.math_window.logic) = (v & 3, v >> 2 & 3),
            0x2C => {
                (0..4).for_each(|i| self.bg[i].above = bit(v, i as u32));
                self.obj_above = bit(v, 4);
            }
            0x2D => {
                (0..4).for_each(|i| self.bg[i].below = bit(v, i as u32));
                self.obj_below = bit(v, 4);
            }
            0x2E => {
                (0..4).for_each(|i| self.bg[i].window.above = bit(v, i as u32));
                self.obj_window.above = bit(v, 4);
            }
            0x2F => {
                (0..4).for_each(|i| self.bg[i].window.below = bit(v, i as u32));
                self.obj_window.below = bit(v, 4);
            }
            0x30 => (self.direct, self.blend, self.math_masks) = (bit(v, 0), bit(v, 1), [v >> 6, v >> 4 & 3]),
            0x31 => {
                self.math = [bit(v, 0), bit(v, 1), bit(v, 2), bit(v, 3), false, bit(v, 4), bit(v, 5)];
                (self.halve, self.subtract) = (bit(v, 6), bit(v, 7));
            }
            0x32 => (0..3).filter(|i| bit(v, 5 + *i as u32)).for_each(|i| self.fixed[i] = v & 31),
            0x33 => {
                (self.interlace, self.obj_interlace, self.overscan) = (bit(v, 0), bit(v, 1), bit(v, 2));
                (self.pseudo, self.extbg) = (bit(v, 3), bit(v, 6));
                self.set_mode();
            }
            _ => {}
        }
    }

    fn set_mode(&mut self) {
        let (depth, bg, obj): ([u8; 4], [[u8; 2]; 4], _) = match self.mode {
            0 => ([0; 4], [[8, 11], [7, 10], [2, 5], [1, 4]], [3, 6, 9, 12]),
            1 if self.bg3_high => ([1, 1, 0, 4], [[5, 8], [4, 7], [1, 10], [0; 2]], [2, 3, 6, 9]),
            1 => ([1, 1, 0, 4], [[6, 9], [5, 8], [1, 3], [0; 2]], [2, 4, 7, 10]),
            m @ 2..=5 => ([[1, 1, 4, 4], [2, 1, 4, 4], [2, 0, 4, 4], [1, 0, 4, 4]][m as usize - 2], [[3, 7], [1, 5], [0; 2], [0; 2]], [2, 4, 6, 8]),
            6 => ([1, 4, 4, 4], [[2, 5], [0; 2], [0; 2], [0; 2]], [1, 3, 4, 6]),
            _ if !self.extbg => ([3, 4, 4, 4], [[2, 2], [0; 2], [0; 2], [0; 2]], [1, 3, 4, 5]),
            _ => ([3, 3, 4, 4], [[3, 3], [1, 5], [0; 2], [0; 2]], [2, 4, 6, 7]),
        };
        for i in 0..4 {
            (self.bg[i].depth, self.bg[i].priority) = (depth[i], bg[i]);
        }
        self.obj_priority = obj;
    }

    /// Masque d'une fenêtre : vrai là où elle s'applique.
    fn window(&self, w: &Window, out: &mut [bool; 256]) {
        let [a, b, c, d] = self.edges;
        match w.enable {
            [false, false] => out.fill(false),
            [true, false] => out.iter_mut().enumerate().for_each(|(x, o)| *o = (x as u8 >= a && x as u8 <= b) != w.invert[0]),
            [false, true] => out.iter_mut().enumerate().for_each(|(x, o)| *o = (x as u8 >= c && x as u8 <= d) != w.invert[1]),
            _ => {
                for (x, o) in out.iter_mut().enumerate() {
                    let x = x as u8;
                    let (one, two) = ((x >= a && x <= b) != w.invert[0], (x >= c && x <= d) != w.invert[1]);
                    *o = match w.logic { 0 => one | two, 1 => one & two, 2 => one != two, _ => one == two };
                }
            }
        }
    }
    fn masks(&self, w: &Window) -> [[bool; 256]; 2] {
        let mut m = [[false; 256]; 2];
        if self.view.windows && (w.above || w.below) {
            let mut one = [false; 256];
            self.window(w, &mut one);
            if w.above { m[0] = one }
            if w.below { m[1] = one }
        }
        m
    }

    /// Finit la ligne et passe à la suivante.
    pub fn end_line(&mut self) {
        self.draw(256);
        self.done = 0;
    }

    fn start_line(&mut self) {
        let on = self.bg.iter().any(|b| b.mosaic);
        if self.v == 1 {
            self.mosaic_at = if on { self.mosaic + 1 } else { 0 };
        }
        if self.mosaic_at > 0 {
            self.mosaic_at -= 1;
            if self.mosaic_at == 0 && on {
                self.mosaic_at = self.mosaic;
            }
        }
        let y = self.v as usize - 1;
        self.hires[y] = self.pseudo || self.is_hires();
        self.modes[y] = if self.blank { 255 } else { self.mode };
        self.objects_on[y] = !self.blank && (self.obj_above || self.obj_below);
        for i in 0..4 {
            self.planes[i][y * 256..][..256].fill(HIDDEN);
            self.scrolls[i][y] = if self.blank || self.bg[i].depth == 4 { [-1; 2] } else {
                let [x, y] = self.bg[i].scroll;
                let [w, h] = self.wrap(i);
                [x as i32 & (w - 1), y as i32 & (h - 1)]
            };
        }
        if !self.blank {
            self.sprites();
        }
    }
    /// Le plan ne paraît que mélangé aux autres : brume, nuages, lumière.
    pub fn is_tint(&self, i: usize) -> bool {
        self.bg[i].below && !self.bg[i].above && !self.is_hires()
    }
    /// Taille à laquelle un plan se répète.
    pub fn wrap(&self, i: usize) -> [i32; 2] {
        let b = &self.bg[i];
        if b.depth == 3 {
            return [1024; 2];
        }
        let wide = if self.is_hires() { 0 } else { b.large as i32 };
        [256 << wide << (b.size & 1), 256 << (b.large as i32) << (b.size >> 1)]
    }

    /// Dessine la ligne jusqu'au point `to`, avec les registres du moment.
    fn draw(&mut self, to: u32) {
        let to = to.min(256);
        if self.v == 0 || self.v >= self.bottom() || to <= self.done {
            return;
        }
        if self.done == 0 {
            self.start_line();
        }
        let (from, to) = (self.done as usize, to as usize);
        self.done = to as u32;
        let hires = self.pseudo || self.is_hires();
        let y = self.v as usize - 1;
        self.hires[y] |= hires;
        let at = (y * 2 + (self.interlace && self.field) as usize) * 512;
        if self.blank {
            self.pixels[at + from * 2..at + to * 2].fill(0);
            return;
        }
        let back = self.cgram[0];
        let fixed = self.fixed[0] as u16 | (self.fixed[1] as u16) << 5 | (self.fixed[2] as u16) << 10;
        let mut above = [Dot { source: COL, priority: 0, color: back }; 256];
        let mut below = [Dot { source: COL, priority: 0, color: if hires { back } else { fixed } }; 256];
        for i in 0..4 {
            let b = &self.bg[i];
            if (b.above || b.below) && b.depth != 4 && self.view.backgrounds[i] {
                if b.depth == 3 { self.mode7(i, from, to, &mut above, &mut below) } else { self.background(i, from, to, &mut above, &mut below) }
            }
        }
        if (self.obj_above || self.obj_below) && self.view.sprites {
            let m = self.masks(&self.obj_window);
            for x in from..to {
                let (priority, color) = self.objects[x];
                if priority != 0 {
                    let d = Dot { source: if color < 192 { 4 } else { 5 }, priority, color: self.cgram[color as usize] };
                    if self.obj_above && !m[0][x] && priority > above[x].priority { above[x] = d }
                    if self.obj_below && !m[1][x] && priority > below[x].priority { below[x] = d }
                }
            }
        }

        let luma = (self.brightness as u32) << 15;
        let calm = !self.view.color_math || self.math_masks[1] == 3 || self.math == [false; 7];
        if calm && self.math_masks[0] == 0 && !hires {
            // Ni mélange ni fenêtre noire : la couleur du dessus, telle quelle.
            for (p, d) in self.pixels[at + from * 2..at + to * 2].chunks_exact_mut(2).zip(&above[from..to]) {
                p.fill(luma | d.color as u32);
            }
            return;
        }
        let mut inside = [false; 256];
        if self.view.windows && self.math_masks.iter().any(|m| matches!(m, 1 | 2)) {
            self.window(&self.math_window, &mut inside);
        }
        let allow = |mask: u8, inside: bool| match mask { 0 => true, 1 => inside, 2 => !inside, _ => false };
        let mut pixels = std::mem::take(&mut self.pixels);
        for x in from..to {
            let lit = allow(self.math_masks[0], inside[x]);
            let open = allow(self.math_masks[1], inside[x]) && self.view.color_math;
            let mix = |a: Dot, b: Dot| {
                let color = if lit { a.color } else { 0 };
                if !open || !self.math[a.source as usize] {
                    return color as u32;
                }
                let halve = self.halve && lit;
                if self.blend { self.combine(color, b.color, halve && b.source != COL) } else { self.combine(color, fixed, halve) }
            };
            let main = luma | mix(above[x], below[x]);
            pixels[at + x * 2 + 1] = main;
            pixels[at + x * 2] = if hires { luma | mix(below[x], above[x]) } else { main };
        }
        self.pixels = pixels;
    }

    fn combine(&self, x: u16, y: u16, halve: bool) -> u32 {
        let (x, y) = (x as u32, y as u32);
        if !self.subtract {
            if halve {
                return (x + y - ((x ^ y) & 0x0421)) >> 1;
            }
            let sum = x + y;
            let carry = (sum - ((x ^ y) & 0x0421)) & 0x8420;
            (sum - carry) | (carry - (carry >> 5))
        } else {
            let diff = x + 0x8420 - y;
            let borrow = (diff - ((x ^ y) & 0x8420)) & 0x8420;
            let r = (diff - borrow) & (borrow - (borrow >> 5));
            if halve { (r & 0x7BDE) >> 1 } else { r }
        }
    }

    /// Couleur prise telle quelle dans le motif, sans palette.
    fn direct_color(color: u32, group: u32) -> u16 {
        ((color << 7 & 0x6000) + (group << 10 & 0x1000) + (color << 4 & 0x380) + (group << 5 & 0x40) + (color << 2 & 0x1C) + (group << 1 & 2)) as u16
    }

    fn tile(&self, b: &Bg, x: u32, y: u32) -> u32 {
        let (tx, ty) = (x >> if self.is_hires() { 4 } else { 3 + b.large as u32 }, y >> (3 + b.large as u32));
        let mut a = (ty & 31) << 5 | tx & 31;
        if tx & 32 != 0 && b.size & 1 != 0 { a += 0x400 }
        if ty & 32 != 0 && b.size & 2 != 0 { a += 0x400 << (b.size & 1) }
        self.vram[(b.map as u32 + a) as usize & 0x7FFF] as u32
    }

    fn background(&mut self, i: usize, from: usize, to: usize, above: &mut [Dot; 256], below: &mut [Dot; 256]) {
        let b = self.bg[i];
        let m = self.masks(&b.window);
        let hires = self.is_hires();
        let by_tile = matches!(self.mode, 2 | 4 | 6);
        let direct = self.direct && i == 0 && matches!(self.mode, 3 | 4);
        let shift = 3 + b.depth as u32;
        let (wide, tall) = (hires || b.large, b.large);
        let tile_width = 3 + wide as u32;
        let mask = 0x0FFFu32 >> b.depth;
        let first = b.tiles as u32 >> shift;
        let palette = if self.mode == 0 { i << 5 } else { 0 };
        let mosaic = b.mosaic && self.view.mosaic;

        let mut hscroll = b.scroll[0] as u32;
        let vscroll = b.scroll[1] as u32;
        let [w, h] = self.wrap(i);
        let hmask = ((w as u32) << hires as u32) - 1;
        // En haute résolution, un plan simple garde sa hauteur : le masque large ne gêne pas.
        let vmask = ((h as u32) << hires as u32) - 1;
        let line = self.v as usize - 1;
        let mut y = self.v;
        if hires {
            hscroll <<= 1;
            if self.interlace {
                y = y << 1 | (self.field && !mosaic) as u32;
            }
        }
        if mosaic {
            y -= (self.mosaic as u32 - self.mosaic_at as u32) << (hires && self.interlace) as u32;
        }

        let mut left = 1u32;
        let (mut color, mut priority, mut rgb, mut high) = (0u32, 0u8, 0u16, 0u16);
        let end = (to << hires as u32) as i32;
        // Sans mosaïque, on commence au motif qui contient le premier point demandé.
        let start = if mosaic { 0 } else { ((from as i32) << hires as u32) & !7 };
        let mut x = start - (hscroll & 7) as i32;
        let (from, bg3) = (from as i32, self.bg[2]);
        while x < end {
            let mut ho = (x as u32).wrapping_add(hscroll);
            let mut vo = y + vscroll;
            if by_tile {
                let valid = 0x2000 << i;
                let ox = (x + (hscroll & 7) as i32) as u32;
                if ox >= 1 << tile_width {
                    let lookup = |row: u32| {
                        self.tile(&bg3, ox - (1 << tile_width) + ((bg3.scroll[0] as u32 & !7) << hires as u32), bg3.scroll[1] as u32 + row)
                    };
                    let one = lookup(0);
                    if self.mode == 4 {
                        if one & valid != 0 {
                            if one & 0x8000 == 0 { ho = ox + (one & !7) } else { vo = y + one }
                        }
                    } else {
                        let two = lookup(8);
                        if one & valid != 0 { ho = ox + (one & !7) }
                        if two & valid != 0 { vo = y + two }
                    }
                }
            }
            (ho, vo) = (ho & hmask, vo & vmask);
            let tile = self.tile(&b, ho, vo);
            let flip = if tile & 0x8000 != 0 { 7 } else { 0 };
            let mirror = tile & 0x4000 != 0;
            let group = tile >> 10 & 7;
            let mut n = tile;
            if wide && (ho & 8 != 0) != mirror { n += 1 }
            if tall && (vo & 8 != 0) != (flip != 0) { n += 16 }
            let a = (((n & 0x3FF) + first & mask) << shift) + (vo & 7 ^ flip);
            let word = |k: u32| self.vram[(a + k) as usize & 0x7FFF] as u64;
            let mut data = word(0);
            if b.depth >= 1 { data |= word(8) << 16 }
            if b.depth >= 2 { data |= word(16) << 32 | word(24) << 48 }
            if data == 0 && !mosaic {
                x += 8;
                continue;
            }
            let base = palette + ((group as usize) << (2 << b.depth)) & 0xFF;
            if !hires && !mosaic {
                let mut dots = 0;
                for k in 0..2 << b.depth {
                    dots |= SPREAD[(data >> (k * 8)) as usize & 0xFF] << k;
                }
                let dots = if mirror { dots.to_be_bytes() } else { dots.to_le_bytes() };
                let priority = b.priority[(tile >> 13 & 1) as usize];
                let high = (tile << 2 & 0x8000) as u16;
                let (one, two) = ((from - x).max(0) as usize, (end - x).min(8) as usize);
                if one < two {
                    let at = (x + one as i32) as usize;
                    let n = two - one;
                    let plane = &mut self.planes[i][line << 8 | at..][..n];
                    let (above, below) = (&mut above[at..][..n], &mut below[at..][..n]);
                    let (hide, mute) = (&m[0][at..][..n], &m[1][at..][..n]);
                    for (k, color) in dots[one..two].iter().enumerate() {
                        if *color == 0 {
                            continue;
                        }
                        let rgb = if direct { Self::direct_color(*color as u32, group) } else { self.cgram[(base + *color as usize) & 0xFF] };
                        let d = Dot { source: i as u8, priority, color: rgb };
                        if b.above && !hide[k] && priority > above[k].priority { above[k] = d }
                        if b.below && !mute[k] && priority > below[k].priority { below[k] = d }
                        if !(hide[k] || mute[k]) { plane[k] = rgb | high }
                    }
                }
                x += 8;
                continue;
            }
            for tx in 0..8 {
                let at = x + tx;
                if at < 0 || at >= end {
                    continue;
                }
                left -= 1;
                if left == 0 {
                    let d = data >> if mirror { tx } else { 7 - tx };
                    color = (d & 1 | d >> 7 & 2 | d >> 14 & 4 | d >> 21 & 8 | d >> 28 & 16 | d >> 35 & 32 | d >> 42 & 64 | d >> 49 & 128) as u32;
                    left = if mosaic { (self.mosaic as u32) << hires as u32 } else { 1 };
                    priority = b.priority[(tile >> 13 & 1) as usize];
                    high = (tile << 2 & 0x8000) as u16;
                    rgb = if direct { Self::direct_color(color, group) } else { self.cgram[(base + color as usize) & 0xFF] };
                }
                let xp = at >> hires as u32;
                if color == 0 || xp < from {
                    continue;
                }
                let xp = xp as usize;
                let d = Dot { source: i as u8, priority, color: rgb };
                if (!hires || at & 1 != 0) && b.above && !m[0][xp] && priority > above[xp].priority { above[xp] = d }
                if (!hires || at & 1 == 0) && b.below && !m[1][xp] && priority > below[xp].priority { below[xp] = d }
                if !(m[0][xp] || m[1][xp]) {
                    self.planes[i][line << 8 | xp] = rgb | high;
                }
            }
            x += 8;
        }
    }

    fn mode7(&mut self, i: usize, from: usize, to: usize, above: &mut [Dot; 256], below: &mut [Dot; 256]) {
        let b = self.bg[i];
        let m = self.masks(&b.window);
        let mosaic = b.mosaic && self.view.mosaic;
        let mut y = self.v as i32;
        if mosaic {
            y -= self.mosaic as i32 - self.mosaic_at as i32;
        }
        if self.m7_flip[1] {
            y = 255 - y;
        }
        let [pa, pb, pc, pd] = [0, 1, 2, 3].map(|i| self.m7[i] as i16 as i32);
        let [cx, cy, sx, sy] = [4, 5, 6, 7].map(|i| sign13(self.m7[i]));
        let clip = |n: i32| if n & 0x2000 != 0 { n | !1023 } else { n & 1023 };
        let start = |p: i32, q: i32, c: i32| (p * clip(sx - cx) & !63) + (q * clip(sy - cy) & !63) + (q * y & !63) + (c << 8);
        let (ox, oy) = (start(pa, pb, cx), start(pc, pd, cy));

        if self.v == FEET && from == 0 && i == 0 {
            self.focus = [ox + pa * 128 >> 8, oy + pc * 128 >> 8];
        }

        let mut left = 1;
        let (mut color, mut priority, mut rgb) = (0, 0, 0);
        for x in if mosaic { 0 } else { from }..to {
            left -= 1;
            if left == 0 {
                left = if mosaic { self.mosaic } else { 1 };
                let px = if self.m7_flip[0] { 255 - x } else { x } as i32;
                let (tx, ty) = (ox + pa * px >> 8, oy + pc * px >> 8);
                let out = (tx | ty) & !1023 != 0;
                color = if out && self.m7_repeat == 2 { 0 } else {
                    let tile = if out && self.m7_repeat == 3 { 0 } else { self.vram[((ty >> 3 & 127) << 7 | tx >> 3 & 127) as usize] & 0xFF };
                    self.vram[(tile as usize) << 6 | (ty as usize & 7) << 3 | tx as usize & 7] >> 8
                };
                priority = b.priority[(color >> 7) as usize];
                if i == 1 {
                    color &= 127;
                }
                rgb = if self.direct && i == 0 { Self::direct_color(color as u32, 0) } else { self.cgram[color as usize] };
            }
            if color == 0 || x < from {
                continue;
            }
            let d = Dot { source: i as u8, priority, color: rgb };
            if b.above && !m[0][x] && priority > above[x].priority { above[x] = d }
            if b.below && !m[1][x] && priority > below[x].priority { below[x] = d }
        }
    }

    /// Place des sprites, sur l'image entière.
    pub fn list(&self, out: &mut Vec<emu_core::Sprite>) {
        if self.objects_on.iter().filter(|o| **o).count() < 16 {
            return;
        }
        for i in 0..128 {
            let o = &self.oam[i * 4..][..4];
            let extra = self.oam[0x200 + i / 4] >> (i & 3) * 2 & 3;
            let (w, h) = self.object_size(self.obj_size as usize, extra & 2 != 0);
            let y = o[1] as i32 + 1;
            // La rangée du milieu suffit : les coins sont souvent vides.
            let base = self.obj_tiles as usize + if o[3] & 1 != 0 { self.obj_name as usize } else { 0 };
            let row = ((o[2] as usize >> 4) + h as usize / 16 & 15) << 4;
            let look = emu_core::look((0..w as usize / 8).flat_map(|c| {
                let a = base + (row + (o[2] as usize + c & 15) << 4) & 0x7FF0;
                self.vram[a..a + 16].iter().flat_map(|v| v.to_le_bytes())
            }));
            out.push([o[0] as i32 - (extra as i32 & 1) * 256, if y > 240 { y - 256 } else { y }, w as i32, h as i32 >> self.obj_interlace as i32, look]);
        }
    }

    /// Choisit et dessine les sprites de la ligne.
    fn sprites(&mut self) {
        self.objects = [(0, 0); 256];
        if !self.obj_above && !self.obj_below {
            return;
        }
        let limit = |n: usize| if self.view.sprite_limit { n } else { usize::MAX };
        let size = self.obj_size as usize;
        let mut items = [(0u8, 0u8); 128];
        let mut count = 0;
        for n in 0..128u8 {
            let i = self.first + n & 127;
            let o = &self.oam[i as usize * 4..][..4];
            let extra = self.oam[0x200 + i as usize / 4] >> (i & 3) * 2 & 3;
            let x = o[0] as i32 | (extra as i32 & 1) << 8;
            let (width, height) = self.object_size(size, extra & 2 != 0);
            if x > 256 && x + width as i32 <= 512 {
                continue;
            }
            // Un sprite s'affiche une ligne plus bas que sa position.
            let y = (self.v as u8).wrapping_sub(o[1]).wrapping_sub(1);
            if y < height >> self.obj_interlace as u8 {
                count += 1;
                if count > limit(32) {
                    break;
                }
                items[count - 1] = (i, y);
            }
        }
        self.range_over |= count > 32;
        let mut tiles = 0;
        for &(i, y) in items[..count.min(limit(32))].iter().rev() {
            let o: [u8; 4] = self.oam[i as usize * 4..][..4].try_into().unwrap();
            let extra = self.oam[0x200 + i as usize / 4] >> (i & 3) * 2 & 3;
            let x = o[0] as u32 | (extra as u32 & 1) << 8;
            let (width, height) = self.object_size(size, extra & 2 != 0);
            let (width, height) = (width as u32, height as u32);
            let mut y = (y as u32) << self.obj_interlace as u32;
            let vflip = o[3] & 0x80 != 0;
            if vflip {
                y = if width == height { height - 1 - y } else if y < width { width - 1 - y } else { width + (width - 1) - (y - width) };
            }
            if self.obj_interlace && self.field {
                y = if vflip { y.wrapping_sub(1) } else { y + 1 };
            }
            y &= 255;
            let base = self.obj_tiles as u32 + if o[3] & 1 != 0 { self.obj_name as u32 } else { 0 };
            let row = ((o[2] as u32 >> 4) + (y >> 3) & 15) << 4;
            let columns = width >> 3;
            let hflip = o[3] & 0x40 != 0;
            let paint = 128 + ((o[3] >> 1 & 7) << 4);
            let priority = self.obj_priority[(o[3] >> 4 & 3) as usize];
            for t in 0..columns {
                let at = x + (t << 3) & 511;
                if x != 256 && at >= 256 && at + 7 < 512 {
                    continue;
                }
                tiles += 1;
                if tiles > limit(34) {
                    break;
                }
                let column = if hflip { columns - 1 - t } else { t };
                let a = (base + ((row + (o[2] as u32 + column & 15)) << 4) & 0x7FF0) + (y & 7);
                let data = self.vram[a as usize] as u32 | (self.vram[a as usize + 8] as u32) << 16;
                for k in 0..8 {
                    let d = data >> if hflip { k } else { 7 - k };
                    let color = (d & 1 | d >> 7 & 2 | d >> 14 & 4 | d >> 21 & 8) as u8;
                    let px = (at + k & 511) as usize;
                    if color != 0 && px < 256 {
                        self.objects[px] = (priority, paint + color);
                    }
                }
            }
        }
        self.time_over |= tiles > 34;
    }
    fn object_size(&self, size: usize, large: bool) -> (u8, u8) {
        if large {
            return ([16, 32, 64, 32, 64, 64, 32, 32][size], [16, 32, 64, 32, 64, 64, 64, 32][size]);
        }
        // Particularité de la puce avec les deux derniers formats entrelacés.
        let height = if self.obj_interlace && size >= 6 { 16 } else { [8, 8, 8, 16, 16, 32, 32, 32][size] };
        ([8, 8, 8, 16, 16, 32, 16, 16][size], height)
    }

    /// Un point du grand plan du mode 7, vu de dessus.
    pub fn floor(&self, x: i32, y: i32) -> u16 {
        let (x, y) = (x as usize & 1023, y as usize & 1023);
        let tile = self.vram[(y >> 3) << 7 | x >> 3] as usize & 0xFF;
        let color = self.vram[tile << 6 | (y & 7) << 3 | x & 7] as usize >> 8;
        if color == 0 { HIDDEN } else { self.cgram[color] }
    }
}
