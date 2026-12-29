//! Puce vidéo de la Mega Drive (Yamaha YM7101), créneau d'accès par créneau d'accès.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub const WIDTH: usize = 320;
/// Deux trames de 240 lignes au plus.
pub const LINES: usize = 480;
/// Valeur d'un pixel de décor qui n'en est pas un : fenêtre fixe ou transparence.
pub const HIDDEN: u8 = 0xFF;
/// Mode « normal » d'une couleur affichée ; 0 est l'ombre et 2 la lumière.
const NORMAL: u16 = 1 << 9;

/// Ce que la puce lit elle-même en mémoire pour ses transferts.
pub trait Source {
    fn fetch(&self, addr: u32) -> u16;
}

#[derive(Default, Clone, Copy)]
struct Slot {
    target: u8,
    addr: u32,
    data: u16,
    upper: bool,
    lower: bool,
    latency: u8,
}
persist!(Slot { target, addr, data, upper, lower, latency });
impl Slot {
    fn empty(&self) -> bool {
        !self.upper && !self.lower
    }
}

#[derive(Default)]
struct Dma {
    mode: u8,
    source: u32,
    length: u16,
    data: u16,
    wait: bool,
    read: bool,
    enable: bool,
    preload: u8,
}
persist!(Dma { mode, source, length, data, wait, read, enable, preload });

#[derive(Default, Clone, Copy)]
struct Irq {
    enable: bool,
    pending: bool,
}
persist!(Irq { enable, pending });

#[derive(Default, Clone, Copy)]
struct Mapping {
    valid: bool,
    width: u32,
    height: u32,
    addr: u32,
    hflip: bool,
    /// Palette et priorité, à la place où un pixel les porte.
    attr: u8,
    x: u32,
}
persist!(Mapping { valid, width, height, addr, hflip, attr, x });

#[derive(Default, Clone, Copy)]
struct Object {
    y: u32,
    link: u8,
    width: u8,
    height: u8,
}
persist!(Object { y, link, width, height });

/// Un pixel : couleur sur 6 bits, priorité au-dessus.
pub const PRIORITY: u8 = 0x40;
fn solid(p: u8) -> bool {
    p & 15 != 0
}
fn above(p: u8) -> bool {
    p & PRIORITY != 0 && solid(p)
}

struct Layer {
    hscroll: u32,
    vscroll: u32,
    generator: u32,
    nametable: u32,
    // Réglages du groupe de 16 pixels en cours : la fenêtre les remplace.
    addr: u32,
    hmask: u32,
    vmask: u32,
    fine_h: u32,
    fine_v: u32,
    pixels: [u8; 352],
    colors: u128,
    extras: u128,
    windowed: [bool; 2],
    mappings: [Mapping; 2],
}
persist!(Layer { hscroll, vscroll, generator, nametable, addr, hmask, vmask, fine_h, fine_v, pixels, colors, extras, windowed, mappings });

impl Layer {
    fn new() -> Self {
        Self {
            hscroll: 0, vscroll: 0, generator: 0, nametable: 0, addr: 0, hmask: 0, vmask: 0, fine_h: 0, fine_v: 0,
            pixels: [0; 352], colors: 0, extras: 0, windowed: [false; 2], mappings: [Mapping::default(); 2],
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Window {
    h: u32,
    right: bool,
    v: u32,
    down: bool,
}
persist!(Window { h, right, v, down });

#[derive(Clone, Copy)]
pub struct View {
    pub sprite_limit: bool,
    pub plane_a: bool,
    pub plane_b: bool,
    pub window: bool,
    pub sprites: bool,
}

/// Travail d'un créneau d'accès à la mémoire vidéo.
#[derive(Clone, Copy)]
enum Op {
    /// Libre pour le processeur.
    Free,
    Refresh,
    MapA(i32),
    MapB(i32),
    TileA(u32),
    TileB(u32),
    /// Dernière lecture d'un groupe de 16 pixels, qui s'affichent.
    Show(u32),
    Object,
    Tile,
    TileScan,
    /// Rafraîchissement si l'écran est éteint, sinon sprite.
    TileOrRefresh,
    TileAScan(u32),
    TileBScan(u32),
    MapBefore,
    Scroll,
}
/// Préparation qui précède un créneau.
#[derive(Clone, Copy, PartialEq)]
enum Pre { None, Block(i32), SpriteEnd, Window, Layers, LayersAndWindow }

const NOTHING: (Pre, Op) = (Pre::None, Op::Free);
const fn line<const N: usize>(h40: bool) -> [(Pre, Op); N] {
    let mut t = [NOTHING; N];
    let mut n = 0;
    let blocks = if h40 { 20 } else { 16 };
    let mut b = 0;
    while b < blocks {
        let i = b as u32;
        t[n] = (Pre::Block(b), Op::MapA(b));
        t[n + 1].1 = if b & 3 == 3 { Op::Refresh } else { Op::Free };
        t[n + 2].1 = Op::TileA(i * 2 + 2);
        t[n + 3].1 = Op::TileA(i * 2 + 3);
        t[n + 4].1 = Op::MapB(b);
        t[n + 5].1 = Op::Object;
        t[n + 6].1 = Op::TileB(i * 2 + 2);
        t[n + 7].1 = Op::Show(i);
        n += 8;
        b += 1;
    }
    n += 2;
    t[n].0 = Pre::SpriteEnd;
    // Motifs des sprites, coupés par quelques créneaux libres.
    let (first, second) = if h40 { (19, 11) } else { (13, 9) };
    let mut i = 0;
    while i < 4 + first + 1 + second {
        t[n].1 = if i < 4 { Op::Tile } else if i == 4 + first { Op::Free } else { Op::TileScan };
        n += 1;
        i += 1;
    }
    if h40 {
        t[n].0 = Pre::LayersAndWindow;
    } else {
        t[n - second].0 = Pre::Window;
        t[n].1 = Op::Free;
        n += 1;
        t[n].0 = Pre::Layers;
    }
    t[n].1 = Op::Scroll;
    n += 1;
    let mut i = 0;
    while i < 4 {
        t[n].1 = Op::TileScan;
        n += 1;
        i += 1;
    }
    t[n] = (Pre::Block(-1), Op::MapA(-1));
    t[n + 1].1 = Op::TileOrRefresh;
    t[n + 2].1 = Op::TileAScan(0);
    t[n + 3].1 = Op::TileAScan(1);
    t[n + 4].1 = Op::MapBefore;
    t[n + 5].1 = Op::TileScan;
    t[n + 6].1 = Op::TileBScan(0);
    t[n + 7].1 = Op::TileBScan(1);
    assert!(n + 8 == N);
    t
}
static H32: [(Pre, Op); 171] = line(false);
static H40: [(Pre, Op); 210] = line(true);

/// Horloge des pixels ralentie pendant la synchronisation en 320 pixels.
const EDCLK: [u8; 17] = [5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 4, 4];

pub struct Vdp {
    pub vram: Vec<u8>,
    vsram: [u16; 40],
    pub cram: [u16; 64],
    /// Point de couleur visible quand la palette change en cours d'image.
    dot: Option2,

    // Commande en cours.
    second: bool,
    target: u8,
    pending: bool,
    addr: u32,
    increment: u32,
    fifo: [Slot; 4],
    prefetch: Slot,
    dma: Dma,
    /// Le transfert tient le bus du processeur.
    pub dma_active: bool,

    hint: Irq,
    vint: Irq,
    hint_counter: u8,
    hint_reload: u8,
    crossed: bool,
    irq_delay: u8,
    /// Niveaux demandés au processeur : bit 0 pour le 4, bit 1 pour le 6.
    pub irq: u8,
    /// Ligne d'interruption du Z80.
    pub z80_int: bool,

    // Registres.
    counter_latch: bool,
    counter_value: u16,
    blank_left: bool,
    mode5: bool,
    v30: bool,
    display: bool,
    background: u8,
    h40: bool,
    interlace: u8,
    shadow: bool,
    slow_clock: bool,
    hscroll_mode: u8,
    hscroll_addr: u32,
    column_scroll: bool,
    plane_w: u32,
    plane_h: u32,
    window: Window,
    window_next: Window,
    window_table: u32,
    sprite_table: u32,
    sprite_generator: u32,
    test: u16,

    // Balayage.
    pos: usize,
    hcounter: u8,
    vcounter: u16,
    top: u16,
    bottom: u16,
    field: bool,
    pub hblank: bool,
    vblank: bool,
    line_h40: bool,
    line_slow: bool,
    shown: bool,
    block_shown: bool,
    refreshing: bool,
    busy: bool,
    edclk: u8,

    a: Layer,
    b: Layer,
    objects: [Object; 80],
    mappings: [Mapping; 21],
    mapping_count: usize,
    visible: [u8; 20],
    visible_count: usize,
    visible_link: u8,
    visible_stop: bool,
    mask_check: bool,
    mask_active: bool,
    pattern: usize,
    slice: u32,
    collision: bool,
    sprites: [u8; 512],

    pub pal: bool,
    pub view: View,
    pub frame_done: bool,
    /// Couleur et mode de chaque pixel, `WIDTH` par ligne.
    pub pixels: Vec<u16>,
    pub widths: [u16; LINES],
    /// L'écran était-il allumé à cette ligne ? Bien des jeux l'éteignent en bas
    /// de l'image pour gagner du temps : sa fin ne dit rien.
    lit: [bool; LINES],
    /// Les deux plans seuls : couleur de palette et priorité, ou `HIDDEN`, et défilement de chaque ligne.
    pub planes: [Vec<u8>; 2],
    pub scrolls: [Vec<[i32; 2]>; 2],
}
type Option2 = [u16; 2];
persist!(Vdp {
    vram, vsram, cram, dot, second, target, pending, addr, increment, fifo, prefetch, dma, dma_active, hint, vint,
    hint_counter, hint_reload, crossed, irq_delay, irq, z80_int, counter_latch, counter_value, blank_left, mode5, v30,
    display, background, h40, interlace, shadow, slow_clock, hscroll_mode, hscroll_addr, column_scroll, plane_w,
    plane_h, window, window_next, window_table, sprite_table, sprite_generator, test, pos, hcounter, vcounter, top,
    bottom, field, hblank, vblank, line_h40, line_slow, shown, block_shown, refreshing, busy, edclk, a, b, objects,
    mappings, mapping_count, visible, visible_count, visible_link, visible_stop, mask_check, mask_active, pattern,
    slice, collision, sprites,
});

fn hflip(v: u32) -> u32 {
    let v = v.swap_bytes();
    v >> 4 & 0x0F0F_0F0F | v << 4 & 0xF0F0_F0F0
}

impl Vdp {
    pub fn new(pal: bool, view: View) -> Self {
        let full = Slot { upper: true, lower: true, ..Slot::default() };
        let mut v = Self {
            vram: vec![0; 0x1_0000], vsram: [0; 40], cram: [0; 64], dot: [0; 2], second: false, target: 0, pending: false,
            addr: 0, increment: 0, fifo: [Slot::default(); 4], prefetch: full, dma: Dma { wait: true, ..Dma::default() },
            dma_active: false, hint: Irq::default(), vint: Irq::default(), hint_counter: 0, hint_reload: 0,
            crossed: false, irq_delay: 0, irq: 0, z80_int: false, counter_latch: false, counter_value: 0,
            blank_left: false, mode5: false, v30: false, display: false, background: 0, h40: false, interlace: 0,
            shadow: false, slow_clock: false, hscroll_mode: 0, hscroll_addr: 0, column_scroll: false, plane_w: 0,
            plane_h: 0, window: Window::default(), window_next: Window::default(), window_table: 0, sprite_table: 0,
            sprite_generator: 0, test: 0, pos: 0, hcounter: 0, vcounter: 0, top: 0, bottom: 0, field: false,
            hblank: false, vblank: false, line_h40: false, line_slow: false, shown: false, block_shown: false,
            refreshing: false, busy: false, edclk: 0, a: Layer::new(), b: Layer::new(), objects: [Object::default(); 80],
            mappings: [Mapping::default(); 21], mapping_count: 0, visible: [0; 20], visible_count: 0, visible_link: 0,
            visible_stop: false, mask_check: false, mask_active: false, pattern: 0, slice: 0, collision: false,
            sprites: [0; 512], pal, view, frame_done: false, pixels: vec![0; WIDTH * LINES], widths: [320; LINES], lit: [false; LINES],
            planes: [vec![HIDDEN; WIDTH * 240], vec![HIDDEN; WIDTH * 240]], scrolls: [vec![[0; 2]; 240], vec![[0; 2]; 240]],
        };
        v.bounds();
        v
    }

    pub fn height(&self) -> usize {
        if self.v30 { 240 } else { 224 }
    }
    /// Deux trames entrelacées, au double de lignes.
    pub fn doubled(&self) -> bool {
        self.interlace == 3
    }
    /// Taille en pixels des plans, au bout de laquelle ils se répètent.
    pub fn wrap(&self) -> [i32; 2] {
        [(32 * (1 + self.plane_w) * 8) as i32, (32 * (1 + self.plane_h) * 8) as i32]
    }

    fn bounds(&mut self) {
        (self.top, self.bottom) = match (self.pal, self.v30) {
            (false, false) => (0x1E5, 0x0EA),
            (false, true) => (0x000, 0x1FF),
            (true, false) => (0x1CA, 0x102),
            (true, true) => (0x1D2, 0x10A),
        };
    }
    fn visible(&self) -> bool {
        self.shown && !self.vblank
    }

    // ---- Mémoires

    fn word(&self, a: u32) -> u16 {
        let i = (a as usize & 0x7FFF) << 1;
        u16::from_be_bytes([self.vram[i], self.vram[i + 1]])
    }
    fn tile(&self, a: u32) -> u32 {
        (self.word(a) as u32) << 16 | self.word(a + 1) as u32
    }
    fn set_byte(&mut self, a: u32, v: u8) {
        let i = a as usize & 0xFFFF;
        self.vram[i] = v;
        // La puce garde une copie d'une partie de la table des sprites.
        let base = if self.line_h40 { self.sprite_table & !0x1FF } else { self.sprite_table };
        let at = (i as u32 >> 1).wrapping_sub(base);
        if at < if self.line_h40 { 320 } else { 256 } {
            let w = self.word(i as u32 >> 1);
            let o = &mut self.objects[at as usize >> 2];
            match at & 3 {
                0 => o.y = w as u32 & 0x3FF,
                1 => (o.link, o.height, o.width) = (w as u8 & 0x7F, (w >> 8 & 3) as u8, (w >> 10 & 3) as u8),
                _ => {}
            }
        }
    }
    fn set_cram(&mut self, a: u32, v: u16) {
        let c = v >> 1 & 7 | v >> 2 & 0x38 | v >> 3 & 0x1C0;
        self.cram[a as usize & 63] = c;
        self.dot = [1, c];
    }
    fn set_vsram(&mut self, a: u32, v: u16) {
        if let Some(s) = self.vsram.get_mut(a as usize & 63) {
            *s = v & 0x7FF;
        }
    }
    fn vscroll(&self, i: usize) -> u32 {
        self.vsram[if i < 40 { i } else { 0 }] as u32 & 0x3FF
    }

    // ---- Ports

    pub fn fifo_full(&self) -> bool {
        !self.fifo[3].empty()
    }
    pub fn prefetch_ready(&self) -> bool {
        self.prefetch.upper && self.prefetch.lower
    }

    pub fn read_data(&mut self) -> u16 {
        self.second = false;
        self.advance();
        self.request();
        self.prefetch.data
    }
    pub fn write_data(&mut self, v: u16) {
        self.second = false;
        self.push(v);
        self.advance();
    }
    fn advance(&mut self) {
        self.addr = (self.addr + self.increment) & 0x1_FFFF;
    }
    fn push(&mut self, v: u16) {
        if let Some(s) = self.fifo.iter_mut().find(|s| s.empty()) {
            *s = Slot { target: self.target, addr: self.addr, data: v, upper: true, lower: true, latency: 2 };
        }
    }
    fn request(&mut self) {
        if self.target & 1 == 0 {
            (self.prefetch.upper, self.prefetch.lower) = (false, false);
        }
    }

    pub fn status(&mut self, open: u16) -> u16 {
        self.second = false;
        let bits = [
            self.pal, self.pending, self.hblank, self.vblank || !self.visible(), self.interlace & 1 != 0 && self.field,
            self.collision, false, self.vint.pending, self.fifo_full(), self.fifo[0].empty(),
        ];
        self.collision = false;
        bits.iter().enumerate().fold(open & 0xFC00, |v, (i, b)| v | (*b as u16) << i)
    }
    pub fn counters(&self) -> u16 {
        if self.counter_latch { self.counter_value } else { self.live_counters() }
    }
    fn live_counters(&self) -> u16 {
        let mut v = self.vcounter;
        if self.interlace & 1 != 0 {
            if self.interlace & 2 != 0 {
                v = v << 1 & 0x1FF;
            }
            v = v & !1 | v >> 8 & 1;
        }
        v << 8 | self.hcounter as u16
    }

    pub fn write_control(&mut self, v: u16) {
        if self.second {
            self.second = false;
            self.addr = self.addr & 0x3FFF | (v as u32 & 7) << 14;
            self.target = self.target & 3 | (v >> 4 & 3) as u8 * 4;
            self.pending |= v & 0x80 != 0 && self.dma.enable;
            self.request();
            if self.pending && self.dma.mode != 2 {
                if self.dma.mode < 2 {
                    self.dma.preload = 7;
                }
                (self.dma.read, self.dma.wait) = (false, false);
            }
            return self.arbitrate();
        }
        self.target = self.target & !3 | (v >> 14) as u8;
        if v >> 14 != 2 {
            self.addr = self.addr & !0x3FFF | v as u32 & 0x3FFF;
            self.second = true;
            return;
        }
        let (reg, w) = (v >> 8 & 31, v as u32 & 0xFF);
        let on = |bit: u32| w >> bit & 1 != 0;
        if !self.mode5 && reg > 10 {
            return;
        }
        let delay = if self.line_h40 { 3 } else { 2 };
        match reg {
            0 => {
                if !self.counter_latch && on(1) {
                    self.counter_value = self.live_counters();
                }
                (self.counter_latch, self.hint.enable, self.blank_left) = (on(1), on(4), on(5));
                self.irq_delay = delay;
            }
            1 => {
                self.mode5 = on(2);
                if self.v30 != on(3) {
                    self.v30 = on(3);
                    self.check_vblank();
                }
                (self.dma.enable, self.vint.enable, self.display) = (on(4), on(5), on(6));
                self.irq_delay = delay;
            }
            2 => self.a.nametable = (w >> 3 & 7) << 12,
            3 => self.window_table = (w >> 1 & 31) << 10,
            4 => self.b.nametable = (w & 7) << 12,
            5 => self.sprite_table = (w & 0x7F) << 8,
            7 => self.background = w as u8 & 0x3F,
            10 => self.hint_reload = w as u8,
            11 => (self.hscroll_mode, self.column_scroll) = (w as u8 & 3, on(2)),
            12 => {
                (self.h40, self.interlace, self.shadow, self.slow_clock) = (on(0), (w >> 1 & 3) as u8, on(3), on(7));
            }
            13 => self.hscroll_addr = (w & 0x3F) << 9,
            15 => self.increment = w,
            16 => (self.plane_w, self.plane_h) = (w & 3, w >> 4 & 3),
            17 => (self.window_next.h, self.window_next.right) = ((w & 31) << 4, on(7)),
            18 => (self.window_next.v, self.window_next.down) = ((w & 31) << 3, on(7)),
            19 => self.dma.length = self.dma.length & 0xFF00 | w as u16,
            20 => self.dma.length = self.dma.length & 0xFF | (w as u16) << 8,
            21 => self.dma.source = self.dma.source & !0xFF | w,
            22 => self.dma.source = self.dma.source & !0xFF00 | w << 8,
            23 => {
                self.dma.source = self.dma.source & 0xFFFF | (w & 0x3F) << 16;
                self.dma.mode = (w >> 6) as u8;
            }
            _ => {}
        }
    }

    // ---- Transferts

    fn arbitrate(&mut self) {
        self.dma_active = self.pending && !self.dma.wait && self.dma.mode <= 1;
    }
    fn dma_address(&self) -> u32 {
        (self.dma.mode as u32 & 1) << 23 | self.dma.source << 1
    }
    fn dma_next(&mut self) {
        let d = &mut self.dma;
        d.source = d.source & !0xFFFF | (d.source + 1) & 0xFFFF;
        d.length = d.length.wrapping_sub(1);
        if d.length == 0 {
            (self.pending, d.wait) = (false, true);
            if d.mode <= 1 {
                d.preload = 0;
            }
        }
        self.advance();
        if self.dma.length == 0 {
            self.arbitrate();
        }
    }
    fn dma_run(&mut self) {
        if !self.pending || self.dma.wait {
            return;
        }
        match self.dma.mode {
            0 | 1 if self.dma.read && !self.fifo_full() => {
                self.dma.read = false;
                self.push(self.dma.data);
                self.dma_next();
            }
            2 if self.fifo[0].empty() && !self.busy => {
                let v = self.dma.data;
                match self.target {
                    1 => self.set_byte(self.addr ^ 1, (v >> 8) as u8),
                    3 => self.set_cram(self.addr >> 1, v),
                    5 => self.set_vsram(self.addr >> 1, v),
                    _ => {}
                }
                self.busy = true;
                self.dma_next();
            }
            3 if !self.busy => {
                self.busy = true;
                self.dma.read = !self.dma.read;
                if self.dma.read {
                    self.dma.data = self.vram[(self.dma.source as usize ^ 1) & 0xFFFF] as u16;
                } else {
                    self.set_byte(self.addr ^ 1, self.dma.data as u8);
                    self.dma_next();
                }
            }
            _ => {}
        }
    }

    /// Créneau libre : une écriture en attente passe, sinon une lecture anticipée.
    fn free(&mut self) {
        self.busy = self.fifo_run() || self.prefetch_run();
    }
    fn fifo_run(&mut self) -> bool {
        let s = self.fifo[0];
        if s.empty() || s.latency > 0 || self.dma_active && self.dma.preload > 0 {
            return false;
        }
        if s.target <= 1 && s.lower {
            // Mémoire vidéo : un octet à la fois.
            self.fifo[0].lower = false;
            if s.target == 1 {
                self.set_byte(s.addr ^ 1, s.data as u8);
            }
            return true;
        }
        match s.target {
            1 => self.set_byte(s.addr, (s.data >> 8) as u8),
            3 => self.set_cram(s.addr >> 1, s.data),
            5 => self.set_vsram(s.addr >> 1, s.data),
            _ => {}
        }
        (self.fifo[0].lower, self.fifo[0].upper) = (false, false);
        if self.pending && self.dma.mode == 2 {
            // Le remplissage part de la valeur suivante, sauf en mémoire vidéo.
            self.dma.data = self.fifo[if s.target == 1 { 0 } else { 1 }].data;
            (self.dma.read, self.dma.wait) = (true, false);
        }
        self.fifo.rotate_left(1);
        true
    }
    fn prefetch_run(&mut self) -> bool {
        if self.prefetch_ready() {
            return false;
        }
        let even = self.addr & !1;
        let byte = |a: u32| self.vram[a as usize & 0xFFFF] as u16;
        let old = self.fifo[0].data;
        let p = self.prefetch;
        let data = match self.target {
            0 if !p.lower => {
                self.prefetch.data = p.data & 0xFF00 | byte(even | 1);
                self.prefetch.lower = true;
                return true;
            }
            0 => p.data & 0xFF | byte(even) << 8,
            4 => self.vsram[(self.addr as usize >> 1 & 63) % 40 * (self.addr as usize >> 1 & 63 < 40) as usize] | old & 0xF800,
            8 => {
                let c = self.cram[self.addr as usize >> 1 & 63];
                (c & 7) << 1 | (c & 0x38) << 2 | (c & 0x1C0) << 3 | old & !0x0EEE
            }
            12 => byte(self.addr ^ 1) | old & 0xFF00,
            _ => p.data,
        };
        (self.prefetch.data, self.prefetch.upper, self.prefetch.lower) = (data, true, true);
        true
    }

    // ---- Interruptions

    fn poll(&mut self) {
        if self.irq_delay > 0 {
            self.irq_delay -= 1;
            return;
        }
        self.irq = (self.hint.enable && self.hint.pending) as u8 | ((self.vint.enable && self.vint.pending) as u8) << 1;
    }
    pub fn acknowledge(&mut self, level: u8) {
        // Prendre en compte une interruption de ligne peut effacer par erreur celle d'image.
        if self.vint.enable && (level == 6 || self.vint.pending) {
            self.vint.pending = false;
        } else {
            self.hint.pending = false;
        }
        self.irq = 0;
    }

    // ---- Balayage

    fn check_vblank(&mut self) {
        if self.vcounter == if self.v30 { 0xF0 } else { 0xE0 } {
            self.set_vblank(true);
        }
        if self.vcounter == 0x1FF {
            self.set_vblank(false);
        }
    }
    fn set_vblank(&mut self, on: bool) {
        self.crossed |= self.vblank != on;
        if self.vblank && !on {
            self.top = self.vcounter;
        }
        self.vblank = on;
    }

    fn htick(&mut self) {
        self.hcounter = self.hcounter.wrapping_add(1);
        let h = self.hcounter;
        let (end, blank, jump, to) = if self.line_h40 { (0xA5, 0xB3, 0xB6, 0xE4) } else { (0x85, 0x93, 0x94, 0xE9) };
        if h == 0 {
            self.z80_int = false;
            if std::mem::take(&mut self.crossed) && self.vblank {
                (self.z80_int, self.vint.pending) = (true, true);
                self.irq_delay = if self.line_h40 { 3 } else { 2 };
            }
        } else if h == 5 {
            self.hblank = false;
        } else if h == end {
            self.vtick();
        } else if h == blank {
            self.hblank = true;
        } else if h == jump {
            self.hcounter = to;
        }
        self.poll();
    }
    fn vtick(&mut self) {
        if self.vblank {
            self.hint_counter = self.hint_reload;
        } else if self.hint_counter == 0 {
            (self.hint_counter, self.hint.pending) = (self.hint_reload, true);
            self.irq_delay = if self.line_h40 { 3 } else { 2 };
        } else {
            self.hint_counter -= 1;
        }
        self.vcounter = if self.vcounter == self.bottom { self.top } else { (self.vcounter + 1) & 0x1FF };
        self.check_vblank();
    }

    /// Termine le créneau en cours, prépare le suivant et rend sa durée.
    pub fn run(&mut self, bus: &impl Source) -> u32 {
        self.htick();
        if self.dot[0] != 0 {
            self.draw_dot(self.hcounter as i32 * 2 + 1, self.dot[1]);
            let next = self.fifo[0];
            if self.visible() || next.empty() || next.target != 3 {
                self.dot[0] = 0;
            } else {
                if next.latency > 1 || self.refreshing {
                    self.dot[1] = self.cram[self.background as usize];
                }
                self.draw_dot(self.hcounter as i32 * 2 + 2, self.dot[1]);
            }
        }
        // Allumer l'écran attend que les écritures en cours soient passées.
        if self.shown && !self.display || self.fifo[0].empty() {
            self.shown = self.display;
        }
        let op = if self.line_h40 { H40[self.pos].1 } else { H32[self.pos].1 };
        if matches!(op, Op::Refresh) || matches!(op, Op::TileOrRefresh) && !self.visible() {
            self.refreshing = true;
            if self.dma_active && self.dma.preload > 0 {
                self.dma.preload = if self.line_h40 { 6 } else { 4 };
            }
        } else {
            if !self.fifo[0].empty() {
                self.fifo.iter_mut().for_each(|s| s.latency = s.latency.saturating_sub(1));
            }
            if self.dma_active && !self.refreshing && !self.dma.read {
                self.dma.data = bus.fetch(self.dma_address());
                self.dma.read = true;
            }
            self.refreshing = false;
            if self.dma_active && self.dma.preload > 0 {
                self.dma.preload -= 1;
            }
        }
        self.busy = true;
        self.work(op);

        self.pos += 1;
        if self.pos == if self.line_h40 { H40.len() } else { H32.len() } {
            self.next_line();
        }
        self.prepare(if self.line_h40 { H40[self.pos].0 } else { H32[self.pos].0 });
        self.dma_run();
        self.duration()
    }

    fn duration(&mut self) -> u32 {
        let h = self.hcounter;
        if self.line_slow && if self.line_h40 { (0xE6..=0xF6).contains(&h) } else { (0xEC..=0xFC).contains(&h) } {
            return (0..4).map(|_| {
                let d = EDCLK[self.edclk as usize];
                self.edclk = (self.edclk + 1) % 17;
                d as u32
            }).sum();
        }
        if self.line_h40 { 16 } else { 20 }
    }

    fn next_line(&mut self) {
        if !self.view.sprite_limit {
            self.all_sprites();
        }
        self.pos = 0;
        if self.vcounter == self.bottom {
            self.frame_done = true;
            self.field = !self.field;
            self.bounds();
        }
        (self.line_h40, self.line_slow, self.edclk) = (self.h40, self.slow_clock, 0);
        self.mappings.iter_mut().for_each(|m| m.valid = false);
        self.mapping_count = 0;
    }

    fn prepare(&mut self, pre: Pre) {
        match pre {
            Pre::None => {}
            Pre::Block(b) => {
                if self.column_scroll {
                    if b < 0 {
                        // La colonne partielle de gauche lit une valeur fausse, comme sur la vraie puce.
                        let v = if self.line_h40 { self.vscroll(38) & self.vscroll(39) } else { 0 };
                        (self.a.vscroll, self.b.vscroll) = (v, v);
                    } else {
                        let i = b as usize * 2;
                        (self.a.vscroll, self.b.vscroll) = (self.vscroll(i), self.vscroll(i + 1));
                    }
                }
                for l in [&mut self.a, &mut self.b] {
                    l.addr = l.nametable;
                    (l.hmask, l.vmask) = (32 * (1 + self.plane_w) - 1, 32 * (1 + self.plane_h) - 1);
                    (l.fine_h, l.fine_v) = (l.hscroll, l.vscroll);
                    // Tailles interdites, que la puce accepte à sa façon.
                    if self.plane_h == 2 {
                        l.vmask = 0x7F & !0x40;
                    }
                    if self.plane_w == 2 {
                        (l.hmask, l.vmask) = (31, 0);
                    }
                }
                if b < 0 {
                    self.a.windowed = [false; 2];
                    return;
                }
                let w = self.window;
                let inside = ((b as u32) << 4 < w.h) != w.right || ((self.vcounter as u32) < w.v) != w.down;
                self.a.windowed = [self.a.windowed[1], inside];
                if inside {
                    self.a.addr = if self.line_h40 { self.window_table & !0x400 } else { self.window_table };
                    (self.a.hmask, self.a.vmask) = (if self.line_h40 { 63 } else { 31 }, 31);
                    (self.a.fine_h, self.a.fine_v) = (0, 0);
                }
            }
            Pre::SpriteEnd => {
                if !self.column_scroll {
                    (self.a.vscroll, self.b.vscroll) = (self.vscroll(0), self.vscroll(1));
                }
                self.sprites.iter_mut().for_each(|p| *p &= !0x3F);
                (self.visible_link, self.visible_count, self.visible_stop) = (0, 0, false);
                (self.pattern, self.slice, self.mask_active) = (0, 0, false);
            }
            Pre::Window => self.window = self.window_next,
            Pre::Layers => {
                self.a.pixels.fill(0);
                self.b.pixels.fill(0);
            }
            Pre::LayersAndWindow => {
                self.prepare(Pre::Layers);
                self.prepare(Pre::Window);
            }
        }
    }

    fn work(&mut self, op: Op) {
        match op {
            Op::Refresh => return,
            Op::TileOrRefresh if self.refreshing => return,
            _ if !self.visible() => {
                self.free();
                if let Op::Show(b) = op {
                    self.show(b);
                }
                return;
            }
            _ => {}
        }
        if let Op::TileA(i) = op && i & 1 == 0 {
            self.block_shown = true;
        }
        match op {
            Op::Free => self.free(),
            Op::Refresh => {}
            Op::MapA(b) => self.map(false, b),
            Op::MapB(b) => self.map(true, b),
            Op::MapBefore => self.map(true, -1),
            Op::TileA(i) => self.pattern(false, i),
            Op::TileB(i) => self.pattern(true, i),
            Op::Show(b) => {
                self.pattern(true, b * 2 + 3);
                self.show(b);
            }
            Op::Object => self.object(),
            Op::Tile => self.sprite_tile(),
            Op::TileScan | Op::TileOrRefresh => {
                self.sprite_tile();
                self.scan();
            }
            Op::TileAScan(i) => {
                self.pattern(false, i);
                self.scan();
            }
            Op::TileBScan(i) => {
                self.pattern(true, i);
                self.scan();
            }
            Op::Scroll => {
                let mask = [0, 7, !7, !0][self.hscroll_mode as usize];
                let a = self.hscroll_addr + ((self.vcounter as u32 & 0xFF & mask) << 1);
                (self.a.hscroll, self.b.hscroll) = (self.word(a) as u32 & 0x3FF, self.word(a + 1) as u32 & 0x3FF);
            }
        }
    }

    fn map(&mut self, second: bool, block: i32) {
        let double = self.interlace == 3;
        let shift = double as u32;
        let field = self.field as u32;
        let vcounter = self.vcounter as u32;
        let l = if second { &self.b } else { &self.a };
        let x = ((block * 16) as u32).wrapping_sub(l.fine_h & !15);
        let y = (if double { vcounter << 1 | field } else { vcounter }) + l.fine_v;
        let (tx, ty) = (x >> 3 & l.hmask, y >> (3 + shift) & l.vmask);
        let at = l.addr + ((ty * (1 + l.hmask) + tx) & 0xFFF);
        let mut extras = l.extras;
        let mappings = [0, 1].map(|i| {
            let d = self.word(at + i) as u32;
            let mut row = y & (7 + shift * 8);
            if d & 0x1000 != 0 {
                row ^= 7 + shift * 8;
            }
            // Priorité et palette, recopiées pour huit pixels.
            let extra = d >> 13 & 7;
            extras = extras << 32 | (extra * 0x1111_1111) as u128;
            Mapping { addr: ((d & 0x7FF) << (4 + shift)) + (row << 1), hflip: d & 0x800 != 0, ..Mapping::default() }
        });
        let l = if second { &mut self.b } else { &mut self.a };
        (l.extras, l.mappings) = (extras, mappings);
    }

    fn pattern(&mut self, second: bool, i: u32) {
        let l = if second { &self.b } else { &self.a };
        let m = l.mappings[i as usize & 1];
        let mut data = self.tile(l.generator | m.addr & 0x7FFF);
        if m.hflip {
            data = hflip(data);
        }
        let l = if second { &mut self.b } else { &mut self.a };
        l.colors = l.colors << 32 | data as u128;
        if i & 1 == 0 {
            return;
        }
        let fine = l.fine_h & 15;
        // Au bord droit de la fenêtre, la puce répète la colonne suivante si le plan est décalé.
        let bug = l.windowed[0] && !l.windowed[1] && l.hscroll & 15 != 0;
        let out = &mut l.pixels[(i as usize >> 1) << 4..][..16];
        let (mut c, mut e) = ((l.colors >> (fine * 4)) as u64, (l.extras >> (fine * 4)) as u64);
        if bug {
            let keep = u64::MAX >> ((l.hscroll & 15) * 4);
            c = c & keep | (l.colors << 64 >> (fine * 4)) as u64 & !keep;
            e = e & keep | (l.extras << 64 >> (fine * 4)) as u64 & !keep;
        }
        for p in out {
            (c, e) = (c.rotate_left(4), e.rotate_left(4));
            let (color, extra) = (c as u8 & 15, e as u8);
            *p = if color != 0 { color | (extra & 3) << 4 } else { 0 } | (extra & 4) << 4;
        }
    }

    // ---- Sprites

    fn line_limit(&self) -> usize {
        if self.line_h40 { 20 } else { 16 }
    }
    fn sprite_y(&self, offset: i32) -> i32 {
        let v = if self.vcounter & 0x100 != 0 { self.vcounter as i32 - 0x200 } else { self.vcounter as i32 };
        if self.interlace == 3 { (offset + v) << 1 | self.field as i32 } else { offset + v }
    }

    fn scan(&mut self) {
        let double = self.interlace == 3;
        let y = self.sprite_y(129);
        for _ in 0..2 {
            if self.visible_stop {
                break;
            }
            let id = self.visible_link;
            let o = self.objects[id as usize];
            self.visible_link = o.link;
            if o.link == 0 || o.link >= if self.line_h40 { 80 } else { 64 } {
                self.visible_stop = true;
            }
            let oy = (o.y & if double { 1023 } else { 511 }) as i32;
            if (oy..oy + ((o.height as i32 + 1) << (3 + double as i32))).contains(&y) {
                self.visible[self.visible_count] = id;
                self.visible_count += 1;
                if self.visible_count >= self.line_limit() {
                    self.visible_stop = true;
                }
            }
        }
    }

    /// Lit la suite d'un sprite : motif, palette et position.
    fn describe(&self, id: u8, y: i32) -> Mapping {
        let double = (self.interlace == 3) as u32;
        let o = self.objects[id as usize];
        let base = if self.line_h40 { self.sprite_table & !0x1FF } else { self.sprite_table };
        let at = base + id as u32 * 4 + 2;
        let (d2, d3) = (self.word(at) as u32, self.word(at + 1) as u32);
        let mut y = (y as u32).wrapping_sub(o.y & if double != 0 { 1023 } else { 511 });
        if d2 & 0x1000 != 0 {
            y = ((o.height as u32 + 1) << (3 + double)).wrapping_sub(1).wrapping_sub(y);
        }
        y &= if double != 0 { 63 } else { 31 };
        Mapping {
            valid: true, width: o.width as u32, height: o.height as u32, hflip: d2 & 0x800 != 0,
            attr: (d2 >> 9 & 0x70) as u8, x: d3 & 0x1FF,
            addr: ((d2 & 0x7FF) << (4 + double)) + (y >> (3 + double) << (4 + double)) + ((y & (7 + double * 8)) << 1),
        }
    }
    fn object(&mut self) {
        // Avec peu de sprites, leurs descriptions sont lues au dernier moment.
        let n = self.visible_count;
        self.visible_count += 1;
        if n < self.line_limit() || self.mapping_count >= 20 {
            return;
        }
        let id = self.visible[self.mapping_count];
        self.mappings[self.mapping_count] = self.describe(id, self.sprite_y(129));
        self.mapping_count += 1;
    }

    fn slice_tile(&self, m: &Mapping, slice: u32) -> u32 {
        let double = (self.interlace == 3) as u32;
        let column = if m.hflip { m.width - slice } else { slice };
        let v = self.tile(self.sprite_generator | (m.addr + ((column * (m.height + 1)) << (4 + double))) & 0x7FFF);
        if m.hflip { hflip(v) } else { v }
    }
    fn plot(&mut self, m: &Mapping, slice: u32, mut data: u32) {
        for i in 0..8 {
            let p = &mut self.sprites[(m.x + slice * 8 + i).wrapping_sub(128) as usize & 511];
            let c = (data >> 28) as u8;
            data <<= 4;
            if solid(*p) {
                self.collision |= c != 0;
            } else {
                *p = c | m.attr;
            }
        }
    }
    fn sprite_tile(&mut self) {
        let m = self.mappings[self.pattern];
        if !m.valid {
            self.mask_check = false;
            return;
        }
        if !self.mask_active {
            if self.mask_check && m.x == 0 {
                self.mask_active = true;
            } else {
                let data = self.slice_tile(&m, self.slice);
                self.plot(&m, self.slice, data);
                self.mask_check |= m.x != 0;
            }
        }
        self.slice += 1;
        if self.slice > m.width {
            self.slice = 0;
            self.pattern += 1;
        }
    }

    /// Place des sprites affichés, en suivant la chaîne comme la puce.
    pub fn list(&self, out: &mut Vec<emu_core::Sprite>) {
        if self.lit.iter().filter(|l| **l).count() < 16 {
            return;
        }
        let double = self.interlace == 3;
        let mut id = 0;
        for _ in 0..80 {
            let o = self.objects[id as usize];
            let y = (o.y & if double { 1023 } else { 511 }) as i32;
            let m = self.describe(id, y);
            let x = m.x as i32;
            // En zéro, il sert à en cacher d'autres.
            if x != 0 {
                let (w, h) = (o.width as i32 + 1, o.height as i32 + 1);
                // Le dessin entier. Renversé, `describe` donne sa dernière ligne au lieu de la première.
                let (tile, upside) = (4 + double as u32, m.addr & 15 != 0);
                let from = ((m.addr >> tile) - if upside { h as u32 - 1 } else { 0 }) << tile << 1;
                let look = emu_core::look((0..(w * h * 32) as u32).map(|i| self.vram[(from + i) as usize & 0xFFFF]));
                out.push([x - 128, (y >> double as i32) - 128, w * 8, h * 8, look]);
            }
            id = o.link;
            if id == 0 || id >= if self.line_h40 { 80 } else { 64 } {
                break;
            }
        }
    }

    /// Variante sans limite par ligne : refait toute la ligne à venir d'un coup.
    fn all_sprites(&mut self) {
        if !self.visible() {
            return;
        }
        let (y, double) = (self.sprite_y(128), self.interlace == 3);
        self.sprites.fill(0);
        let collision = self.collision;
        let (mut id, mut seen) = (0, false);
        for _ in 0..80 {
            let o = self.objects[id as usize];
            let oy = (o.y & if double { 1023 } else { 511 }) as i32;
            if (oy..oy + ((o.height as i32 + 1) << (3 + double as i32))).contains(&y) {
                let m = self.describe(id, y);
                if m.x == 0 && seen {
                    break;
                }
                seen |= m.x != 0;
                for s in 0..=m.width {
                    let data = self.slice_tile(&m, s);
                    self.plot(&m, s, data);
                }
            }
            id = o.link;
            if id == 0 || id >= if self.line_h40 { 80 } else { 64 } {
                break;
            }
        }
        self.collision = collision;
    }

    // ---- Affichage

    fn row(&self) -> Option<usize> {
        let y = self.vcounter as usize;
        (y < self.height()).then_some(if self.interlace == 3 { y * 2 + self.field as usize } else { y })
    }

    fn draw_dot(&mut self, h: i32, c: u16) {
        // Le point tombe au milieu de la ligne en cours, déjà dessinée à cet endroit.
        let x = h - if self.line_h40 { 26 } else { 24 };
        let edge = if self.line_h40 { 320 } else { 256 };
        // En fin de ligne le compteur vertical a déjà avancé.
        if let Some(y) = self.row() && (0..edge).contains(&x) && self.pos < 165 {
            self.pixels[y * WIDTH + x as usize] = NORMAL | c;
        }
    }

    fn show(&mut self, block: u32) {
        let Some(y) = self.row() else { return };
        let den = std::mem::take(&mut self.block_shown);
        let x0 = block as usize * 16;
        self.widths[y] = if self.line_h40 { 320 } else { 256 };
        if block == 8 {
            self.lit[y] = den;
        }
        let backdrop = NORMAL | self.cram[self.background as usize & 63];
        let plain = self.vcounter as usize;
        if !den || self.vcounter == self.top && !self.v30 {
            self.pixels[y * WIDTH + x0..][..16].fill(backdrop);
            self.planes.iter_mut().for_each(|p| p[plain * WIDTH + x0..][..16].fill(HIDDEN));
            return;
        }
        let v = self.view;
        let windowed = self.a.windowed[1];
        let show_a = if windowed { v.window } else { v.plane_a };
        for x in x0..x0 + 16 {
            let (ra, rb) = (self.a.pixels[16 + x], self.b.pixels[16 + x]);
            let hide = |p: u8| if solid(p) { p } else { HIDDEN };
            self.planes[0][plain * WIDTH + x] = if windowed { HIDDEN } else { hide(ra) };
            self.planes[1][plain * WIDTH + x] = hide(rb);
            let a = if show_a { ra } else { 0 };
            let b = if v.plane_b { rb } else { 0 };
            let s = if v.sprites { self.sprites[x] } else { 0 };
            let behind = if above(a) || solid(a) && !above(b) { a } else if solid(b) { b } else { self.background };
            let front = above(s) || solid(s) && !above(b) && !above(a);
            let mut pixel = if front { s } else { behind };
            let mut mode = 1;
            if self.shadow {
                mode = ((a | b) & PRIORITY != 0) as u16;
                if front {
                    match s & 0x3F {
                        0x0E | 0x1E | 0x2E => mode = 1,
                        0x3E => (mode, pixel) = (mode + 1, behind),
                        0x3F => (mode, pixel) = (0, behind),
                        _ => mode |= (s & PRIORITY != 0) as u16,
                    }
                }
            }
            self.pixels[y * WIDTH + x] = mode << 9 | self.cram[pixel as usize & 63];
        }
        if block == 0 && self.blank_left {
            self.pixels[y * WIDTH..][..8].fill(backdrop);
        }
        if block == 8 {
            let wrap = self.wrap();
            for (i, l) in [&self.a, &self.b].into_iter().enumerate() {
                self.scrolls[i][plain] = [(-(l.hscroll as i32)).rem_euclid(wrap[0]), (l.vscroll as i32).rem_euclid(wrap[1])];
            }
        }
    }
}
