//! Puce vidéo Ricoh 2C02 et ses cousines, point par point.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use crate::cart::Cart;
use emu_core::persist;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Region { Ntsc, Pal, Dendy }

/// Point de décor non affiché.
pub const HIDDEN: u16 = 0xFFFF;
const NONE: u8 = 64;
/// Bits horizontaux de l'adresse de défilement ; les autres sont verticaux.
const HORIZONTAL: u16 = 0x041F;

const BOOT_COLORS: [u8; 32] = [
    0x09, 0x01, 0x00, 0x01, 0x00, 0x02, 0x02, 0x0D, 0x08, 0x10, 0x08, 0x24, 0x00, 0x00, 0x04, 0x2C,
    0x09, 0x01, 0x34, 0x03, 0x00, 0x04, 0x00, 0x14, 0x08, 0x3A, 0x00, 0x02, 0x00, 0x20, 0x2C, 0x08,
];

#[derive(Clone, Copy)]
struct Sprite {
    id: u8,
    y: u8,
    tile: u8,
    attr: u8,
    x: u8,
    low: u8,
    high: u8,
    counting: bool,
}
persist!(Sprite { id, y, tile, attr, x, low, high, counting });
impl Default for Sprite {
    fn default() -> Self {
        Self { id: NONE, y: 0xFF, tile: 0xFF, attr: 0xFF, x: 0xFF, low: 0, high: 0, counting: false }
    }
}

pub struct View {
    pub background: bool,
    pub sprites: bool,
    pub sprite_limit: bool,
}

pub struct Ppu {
    pub region: Region,
    pub view: View,
    pub pixels: Vec<u16>,
    /// Le fond seul, et le défilement de chaque ligne.
    pub scenery: Vec<u16>,
    pub scrolls: Vec<[i32; 2]>,
    pub frame_done: bool,
    quiet: bool,
    /// Vrai si la ligne montre au moins un sprite.
    busy: bool,
    /// Sprites au-delà de la limite matérielle, pour la ligne en cours.
    extra: [u8; 256],

    pub oam: Vec<u8>,
    soam: [u8; 32],
    colors: [u8; 32],

    pub lx: u16,
    pub ly: u16,
    bus: u16,
    mdr: u8,
    field: bool,
    skip: bool,
    nmi_hold: bool,
    nmi_flag: bool,
    nmi_line: bool,
    pub nmi: bool,

    step32: bool,
    sprite_table: u16,
    back_table: u16,
    tall: bool,
    nmi_enable: bool,
    grayscale: bool,
    back_edge: bool,
    sprite_edge: bool,
    back_on: bool,
    sprite_on: bool,
    emphasis: u16,
    hit: bool,
    overflow: bool,

    /// Adresse courante, adresse préparée, défilement fin, première ou seconde écriture.
    v: u16,
    t: u16,
    fine: u8,
    second: bool,
    delay: u8,
    blocking: u8,
    read_latch: u8,

    name: u16,
    attribute: u8,
    low: u8,
    high: u8,
    /// Quatre registres de 16 bits côte à côte : motif puis couleur.
    shift: u64,
    /// Teinte de chaque case de la palette, accentuation comprise.
    tints: [u16; 32],
    ids: [u8; 8],
    sprites: [Sprite; 8],

    oam_at: u8,
    oam_data: u8,
    oam_done: bool,
    soam_at: u8,
    soam_full: bool,
}
persist!(Ppu {
    oam, soam, colors, lx, ly, bus, mdr, field, skip, nmi_hold, nmi_flag, nmi_line, nmi, step32, sprite_table, back_table,
    tall, nmi_enable, grayscale, back_edge, sprite_edge, back_on, sprite_on, emphasis, hit, overflow, v, t, fine, second,
    delay, blocking, read_latch, name, attribute, low, high, shift, tints, ids, sprites, oam_at, oam_data, oam_done, soam_at,
    soam_full, extra, quiet, busy,
});

impl Ppu {
    pub fn new(region: Region) -> Self {
        let mut p = Self {
            region, view: View { background: true, sprites: true, sprite_limit: true }, pixels: vec![0x0F; 256 * 240],
            scenery: vec![HIDDEN; 256 * 240], scrolls: vec![[0; 2]; 240], frame_done: false, quiet: false, busy: true, extra: [0; 256],
            oam: vec![0; 256], soam: [0; 32], colors: BOOT_COLORS, lx: 0, ly: 0, bus: 0, mdr: 0, field: false, skip: false,
            nmi_hold: false, nmi_flag: false, nmi_line: false, nmi: false, step32: false, sprite_table: 0, back_table: 0,
            tall: false, nmi_enable: false, grayscale: false, back_edge: false, sprite_edge: false, back_on: false,
            sprite_on: false, emphasis: 0, hit: false, overflow: false, v: 0, t: 0, fine: 0, second: false, delay: 0,
            blocking: 0, read_latch: 0, name: 0, attribute: 0, low: 0, high: 0, shift: 0, tints: [0; 32], ids: [NONE; 8],
            sprites: Default::default(), oam_at: 0, oam_data: 0, oam_done: false, soam_at: 0, soam_full: false,
        };
        p.retint();
        p
    }

    fn lines(&self) -> u16 {
        if self.region == Region::Ntsc { 262 } else { 312 }
    }
    fn vblank(&self) -> u16 {
        if self.region == Region::Dendy { 291 } else { 241 }
    }
    fn enable(&self) -> bool {
        self.back_on || self.sprite_on
    }
    fn rendering(&self) -> bool {
        self.enable() && (self.ly < 240 || self.ly == self.lines() - 1)
    }
    /// Lignes où la puce relit la liste des sprites pour elle-même.
    fn evaluates(&self) -> bool {
        self.ly < 240 || self.region == Region::Pal && (264..=310).contains(&self.ly)
    }
    fn set_nmi(&mut self, line: bool) {
        self.nmi |= line && !self.nmi_line;
        self.nmi_line = line;
    }
    fn color(&self, i: u8) -> u16 {
        let i = if i & 3 == 0 { i & 15 } else { i & 31 };
        (self.colors[i as usize] & if self.grayscale { 0x30 } else { 0x3F }) as u16
    }

    fn load(&mut self, cart: &mut Cart, a: u16) -> u8 {
        if !self.enable() {
            return 0;
        }
        self.bus = a & 0x3FFF;
        cart.bus(self.bus);
        cart.read_chr(self.bus)
    }
    fn name_address(&self) -> u16 {
        0x2000 | self.v & 0xFFF
    }
    fn attribute_address(&self) -> u16 {
        0x23C0 | self.v & 0xC00 | self.v >> 4 & 0x38 | self.v >> 2 & 7
    }

    fn next_x(&mut self) {
        if self.v & 31 == 31 { self.v ^= 0x41F } else { self.v += 1 }
    }
    fn next_y(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000;
            return;
        }
        self.v &= 0xFFF;
        match self.v >> 5 & 31 {
            29 => self.v = (self.v & !0x3E0) ^ 0x800,
            31 => self.v &= !0x3E0,
            _ => self.v += 0x20,
        }
    }

    fn shift(&mut self) -> u8 {
        if !self.enable() {
            return 0;
        }
        const LANES: u64 = 0x0001_0001_0001_0001;
        // La multiplication rassemble les quatre bits, un par registre.
        let bits = self.shift >> (15 - self.fine) & LANES;
        self.shift = self.shift << 1 & !LANES | 1 << 16;
        (bits.wrapping_mul(1 << 48 | 1 << 33 | 1 << 18 | 1 << 3) >> 48) as u8 & 15
    }
    fn reload(&mut self) {
        let fill = |bit: u8| if self.attribute & bit != 0 { 0xFFu64 } else { 0 };
        self.shift = self.shift & 0xFF00_FF00_FF00_FF00 | self.low as u64 | (self.high as u64) << 16 | fill(1) << 32 | fill(2) << 48;
    }
    fn retint(&mut self) {
        self.tints = std::array::from_fn(|i| self.emphasis | self.color(i as u8));
    }

    fn pixel(&mut self) {
        let x = self.lx as usize - 1;
        let mut back = self.shift();
        if back & 3 == 0 || !self.back_on || !self.back_edge && x < 8 {
            back = 0;
        }
        let on = self.enable();
        let (mut object, mut behind) = (0, false);
        // Rien à parcourir sur la plupart des lignes.
        let list: &mut [Sprite] = if self.busy { &mut self.sprites } else { &mut [] };
        for s in list.iter_mut().rev() {
            if s.id == NONE {
                continue;
            }
            if s.x == 0 {
                s.counting = false;
            }
            if s.counting {
                s.x -= 1;
                continue;
            }
            if !on {
                continue;
            }
            let p = s.low >> 7 | s.high >> 7 << 1;
            s.low <<= 1;
            s.high <<= 1;
            if p == 0 || !self.sprite_on || !self.sprite_edge && x < 8 {
                continue;
            }
            if s.id == 0 && back != 0 && x != 255 {
                self.hit = true;
            }
            (object, behind) = (16 | (s.attr & 3) << 2 | p, s.attr & 0x20 != 0);
        }
        if object == 0 && self.extra[x] != 0 && self.sprite_on && (self.sprite_edge || x >= 8) {
            (object, behind) = (self.extra[x] & 31, self.extra[x] & 0x20 != 0);
        }
        if !self.view.sprites {
            object = 0;
        }
        let at = self.ly as usize * 256 + x;
        self.scenery[at] = if self.back_on && (self.back_edge || x >= 8) { self.tints[back as usize & 31] } else { HIDDEN };
        if !self.view.background {
            back = 0;
        }
        let shown = if object != 0 && (back == 0 || !behind) { object } else { back };
        let shown = if on || self.v & 0x3FFF < 0x3F00 { shown } else { self.v as u8 & 31 };
        self.pixels[at] = self.tints[shown as usize & 31];
    }

    /// Lectures de la cartouche et dessin : ce qui précède chaque point.
    #[inline]
    fn fetch(&mut self, cart: &mut Cart) {
        let lx = self.lx;
        match lx {
            0 => {}
            1..=256 | 321..=336 => {
                if lx == 1 {
                    self.ids = [NONE; 8];
                }
                match lx & 7 {
                    1 => {
                        if lx != 1 && lx != 321 {
                            self.reload();
                        }
                        let a = self.name_address();
                        self.name = self.back_table | (self.load(cart, a) as u16) << 4 | self.v >> 12 & 7;
                    }
                    3 => {
                        let a = self.attribute_address();
                        self.attribute = self.load(cart, a) >> (self.v >> 4 & 4 | self.v & 2);
                    }
                    5 => self.low = self.load(cart, self.name),
                    7 => self.high = self.load(cart, self.name + 8),
                    _ => {}
                }
                if lx > 256 {
                    self.shift();
                } else if self.ly < 240 {
                    self.pixel();
                }
            }
            257..=320 => {
                if lx == 257 {
                    self.reload();
                    for (i, s) in self.sprites.iter_mut().enumerate() {
                        let [y, tile, attr, x] = self.soam[i * 4..][..4].try_into().unwrap();
                        *s = Sprite { id: self.ids[i], y, tile, attr, x, ..*s };
                    }
                    self.busy = self.ids[0] != NONE;
                    self.beyond(cart);
                }
                let i = (lx as usize - 257) / 8;
                match lx & 7 {
                    1 => _ = self.load(cart, self.name_address()),
                    3 => _ = self.load(cart, self.attribute_address()),
                    n @ (5 | 7) => {
                        let s = self.sprites[i];
                        let a = self.sprite_address(s.tile, s.attr, self.ly.wrapping_sub(s.y as u16));
                        let v = self.load(cart, a + if n == 7 { 8 } else { 0 });
                        let v = if s.attr & 0x40 != 0 { v.reverse_bits() } else { v };
                        if n == 5 { self.sprites[i].low = v } else { self.sprites[i].high = v }
                    }
                    _ => {}
                }
            }
            337 | 339 => {
                if lx == 337 {
                    self.reload();
                }
                self.load(cart, self.name_address());
                if lx == 337 {
                    self.skip = self.region == Region::Ntsc && self.enable() && self.field && self.ly == self.lines() - 1;
                } else if self.enable() {
                    self.sprites.iter_mut().for_each(|s| s.counting = true);
                }
            }
            _ => {}
        }
    }
    /// Place des sprites, sur l'image entière.
    pub fn list(&self, cart: &Cart, out: &mut Vec<emu_core::Sprite>) {
        let h = if self.tall { 16 } else { 8 };
        out.extend(self.oam.chunks_exact(4).filter(|s| s[0] < 239).map(|s| {
            let a = self.sprite_address(s[1], 0, 0);
            [s[3] as i32, s[0] as i32 + 1, 8, h, emu_core::look((0..h as u16 * 2).map(|i| cart.peek_sprite(a + i)))]
        }));
    }

    fn sprite_address(&self, tile: u8, attr: u8, line: u16) -> u16 {
        let (tile, mask) = (tile as u16, if self.tall { 15 } else { 7 });
        let y = (line ^ if attr & 0x80 != 0 { mask } else { 0 }) & mask;
        let base = if self.tall { (tile & !1) << 4 | (tile & 1) << 12 } else { self.sprite_table | tile << 4 };
        base + y + (y & 8)
    }

    /// Dessine les sprites que la console aurait abandonnés sur la ligne suivante.
    fn beyond(&mut self, cart: &Cart) {
        if self.view.sprite_limit {
            return;
        }
        self.extra = [0; 256];
        if self.ly >= 240 || self.ids[7] == NONE {
            return;
        }
        // Des sprites empilés au même endroit servent de cache : la limite est voulue.
        if self.sprites.iter().all(|s| s.x == self.sprites[0].x) {
            return;
        }
        let height = if self.tall { 16 } else { 8 };
        let on_line: Vec<_> = self.oam.chunks_exact(4).filter(|s| self.ly.wrapping_sub(s[0] as u16) < height).skip(8).collect();
        for s in on_line.into_iter().rev() {
            let a = self.sprite_address(s[1], s[2], self.ly - s[0] as u16);
            let (mut low, mut high) = (cart.peek_sprite(a), cart.peek_sprite(a + 8));
            if s[2] & 0x40 != 0 {
                (low, high) = (low.reverse_bits(), high.reverse_bits());
            }
            for x in s[3] as usize..(s[3] as usize + 8).min(256) {
                let p = low >> 7 | high >> 7 << 1;
                (low, high) = (low << 1, high << 1);
                if p != 0 {
                    self.extra[x] = 16 | (s[2] & 3) << 2 | p | s[2] & 0x20;
                }
            }
        }
    }

    #[inline]
    fn evaluate(&mut self) {
        let lx = self.lx;
        match lx {
            0 => {}
            1..=64 => {
                if lx & 1 == 1 {
                    self.oam_data = 0xFF;
                } else {
                    self.soam[lx as usize / 2 - 1] = 0xFF;
                }
                if lx == 64 {
                    self.soam_at = 0;
                }
            }
            65..=256 if lx & 1 == 1 => self.oam_data = self.oam[self.oam_at as usize],
            65..=256 => {
                let at = self.soam_at as usize;
                if self.oam_done {
                    self.oam_at = self.oam_at.wrapping_add(4);
                    if self.soam_full {
                        self.oam_data = self.soam[at];
                    }
                    return;
                }
                let on_line = self.ly.wrapping_sub(self.oam_data as u16) < if self.tall { 16 } else { 8 };
                if self.soam_full {
                    self.oam_data = self.soam[at];
                } else {
                    self.soam[at] = self.oam_data;
                }
                if at & 3 == 0 {
                    if !on_line {
                        // Une fois la liste pleine, la puce se trompe d'octet d'un sprite à l'autre.
                        let slip = if self.soam_full { self.oam_at + 1 & 3 } else { 0 };
                        self.oam_at = (self.oam_at & 0xFC).wrapping_add(4) | slip;
                        self.oam_done |= self.oam_at < 4;
                        return;
                    }
                    if self.soam_full {
                        self.overflow = true;
                    } else {
                        self.ids[at / 4] = (lx != 66) as u8;
                    }
                }
                self.soam_at = self.soam_at + 1 & 31;
                self.oam_at = self.oam_at.wrapping_add(1);
                self.oam_done |= self.oam_at == 0;
                self.soam_full |= self.soam_at == 0;
            }
            257..=320 => {
                (self.oam_at, self.soam_at, self.oam_done, self.soam_full) = (0, 0, false, false);
                let n = lx as usize - 257;
                self.oam_data = self.soam[n / 8 * 4 + (n & 7).min(3)];
            }
            _ => self.oam_data = self.soam[0],
        }
    }

    fn scroll(&mut self) {
        match self.lx {
            1..=256 | 321..=336 if self.lx & 7 == 0 => {
                self.next_x();
                if self.lx == 256 {
                    self.next_y();
                }
            }
            257 => self.v = self.v & !HORIZONTAL | self.t & HORIZONTAL,
            280..=304 if self.ly >= 240 => self.v = self.v & HORIZONTAL | self.t & !HORIZONTAL,
            _ => {}
        }
    }
    fn transfer(&mut self, cart: &mut Cart) {
        let (on, lx) = (self.rendering(), self.lx);
        // Écrire l'adresse au moment où la puce avance la sienne mélange les deux.
        if on && lx != 0 && lx & 7 == 0 && (lx <= 256 || lx > 320) {
            self.t &= self.v | !HORIZONTAL;
        }
        if on && lx == 256 {
            self.t &= self.v | HORIZONTAL;
        }
        self.v = self.t;
        if !on {
            self.bus = self.v & 0x3FFF;
            cart.bus(self.bus);
        }
    }

    #[inline]
    pub fn dot(&mut self, cart: &mut Cart) {
        // Pendant les lignes cachées, il ne se passe presque rien.
        if self.ly >= 240 && self.quiet && self.lx > 2 && self.lx < 340 && self.delay == 0 {
            self.blocking = self.blocking.saturating_sub(1);
            self.lx += 1;
            return;
        }
        self.full_dot(cart);
    }
    #[inline(never)]
    fn full_dot(&mut self, cart: &mut Cart) {
        let (lx, ly, last) = (self.lx, self.ly, self.lines() - 1);
        if lx == 0 {
            self.quiet = (240..last).contains(&ly) && !self.evaluates();
        }
        let drawn = ly < 240 || ly == last;
        if drawn {
            if lx == 0 && ly < 240 {
                self.start_line();
            }
            self.fetch(cart);
        }

        self.blocking = self.blocking.saturating_sub(1);
        if self.delay > 0 {
            self.delay -= 1;
            if self.delay == 0 {
                self.transfer(cart);
            }
        }
        if self.enable() {
            if ly == last && (1..=8).contains(&lx) && self.oam_at >= 8 {
                self.oam[lx as usize - 1] = self.oam[(self.oam_at as usize & 0xF8) + lx as usize - 1];
            }
            if self.evaluates() {
                self.evaluate();
            }
            if drawn {
                self.scroll();
            }
        }
        if !drawn || lx < 3 {
            let start = self.vblank();
            if ly == start - 1 && lx == 1 {
                self.bus = self.v & 0x3FFF;
                cart.bus(self.bus);
            }
            if ly == start - 1 && lx == 340 {
                self.nmi_hold = true;
            }
            if ly == last - 1 && lx == 340 {
                (self.hit, self.overflow, self.nmi_hold) = (false, false, false);
            }
            if ly == start || ly == last {
                if lx == 0 {
                    self.nmi_flag = self.nmi_hold;
                } else if lx == 2 {
                    self.set_nmi(self.nmi_enable && self.nmi_flag);
                }
            }
        }

        self.lx += 1;
        if self.lx == 341 || self.lx == 340 && std::mem::take(&mut self.skip) {
            self.lx = 0;
            self.ly += 1;
            if self.ly == 240 {
                self.frame_done = true;
            } else if self.ly > last {
                self.ly = 0;
                self.field = !self.field;
                self.mdr = 0;
            }
        }
    }
    fn start_line(&mut self) {
        // La puce a déjà lu deux motifs d'avance.
        let v = self.v as i32;
        let x = (v >> 10 & 1) * 256 + (v & 31) * 8 + self.fine as i32 - 16;
        let y = (v >> 11 & 1) * 240 + (v >> 5 & 31) * 8 + (v >> 12 & 7) - self.ly as i32;
        self.scrolls[self.ly as usize] = if self.back_on { [x.rem_euclid(512), y.rem_euclid(480)] } else { [-1; 2] };
    }

    fn after_data(&mut self, cart: &mut Cart) {
        if self.rendering() {
            self.next_x();
            self.next_y();
        } else {
            self.v = self.v + if self.step32 { 32 } else { 1 } & 0x7FFF;
            self.bus = self.v & 0x3FFF;
            cart.bus(self.bus);
        }
    }

    pub fn read(&mut self, a: u16, cart: &mut Cart) -> u8 {
        let mut v = self.mdr;
        match a & 7 {
            2 => {
                v = v & 31 | (self.overflow as u8) << 5 | (self.hit as u8) << 6 | (self.nmi_flag as u8) << 7;
                (self.second, self.nmi_hold, self.nmi_flag) = (false, false, false);
                self.set_nmi(false);
            }
            4 => v = if self.enable() && (self.evaluates() || self.ly == self.lines() - 1) { self.oam_data } else { self.oam[self.oam_at as usize] },
            7 if self.blocking == 0 => {
                v = self.read_latch;
                self.read_latch = cart.read_data(self.bus);
                if self.bus >= 0x3F00 {
                    v = self.color(self.bus as u8 & 31) as u8 | self.mdr & 0xC0;
                }
                self.after_data(cart);
                self.blocking = 6;
            }
            _ => {}
        }
        self.mdr = v;
        v
    }

    /// `open` : dernière valeur vue sur le bus, encore présente au début de l'écriture.
    pub fn write(&mut self, a: u16, v: u8, open: u8, cart: &mut Cart) {
        self.mdr = v;
        let on = |b: u8| v >> b & 1 != 0;
        let glitch = self.lx == 257 && self.rendering();
        let (w, o) = (v as u16, open as u16);
        match a & 7 {
            0 => {
                self.t = self.t & !0xC00 | (w & 3) << 10;
                if glitch {
                    self.v = self.v & !0x400 | (o & 1) << 10;
                }
                self.step32 = on(2);
                self.sprite_table = (w >> 3 & 1) << 12;
                self.back_table = (w >> 4 & 1) << 12;
                (self.tall, self.nmi_enable) = (on(5), on(7));
                self.set_nmi(self.nmi_enable && self.nmi_hold && self.nmi_flag);
            }
            1 => {
                (self.grayscale, self.back_edge, self.sprite_edge, self.back_on, self.sprite_on) = (on(0), on(1), on(2), on(3), on(4));
                self.emphasis = w >> 5 << 6;
                self.retint();
            }
            3 => self.oam_at = v,
            4 => {
                if self.enable() && (self.evaluates() || self.ly == self.lines() - 1) {
                    self.oam_at = (self.oam_at & 0xFC).wrapping_add(4);
                    return;
                }
                self.oam[self.oam_at as usize] = if self.oam_at & 3 == 2 { v & 0xE3 } else { v };
                self.oam_at = self.oam_at.wrapping_add(1);
            }
            5 => {
                if !self.second {
                    self.fine = v & 7;
                    self.t = self.t & !31 | w >> 3;
                    if glitch {
                        self.v = self.v & !31 | o >> 3;
                    }
                } else {
                    self.t = self.t & 0xC1F | (w & 7) << 12 | (w >> 3) << 5;
                }
                self.second = !self.second;
            }
            6 => {
                if !self.second {
                    self.t = self.t & 0xFF | (w & 0x3F) << 8;
                    if glitch {
                        self.v = self.v & !0xC00 | (o >> 2 & 3) << 10;
                    }
                } else {
                    self.t = self.t & 0x7F00 | w;
                    self.delay = 3;
                }
                self.second = !self.second;
            }
            7 => {
                if self.bus >= 0x3F00 {
                    let i = self.bus as usize & 31;
                    self.colors[i] = v & 63;
                    if i & 3 == 0 {
                        self.colors[i ^ 16] = v & 63;
                    }
                    self.retint();
                } else {
                    cart.write_chr(self.bus, v);
                }
                self.after_data(cart);
            }
            _ => {}
        }
    }

    /// Y a-t-il un point clair, encore chaud, là où vise le pistolet ?
    pub fn light(&self, [ax, ay]: [i32; 2], luma: &[bool]) -> bool {
        let (lx, ly) = (self.lx as i32, self.ly as i32);
        (ay - 4..=ay + 4).any(|y| {
            let seen = (0..240).contains(&y) && (ly > y || ly == y && lx > ax) && ly - y < 20;
            seen && (ax - 4..=ax + 4).any(|x| (0..256).contains(&x) && luma[self.pixels[y as usize * 256 + x as usize] as usize & 511])
        })
    }
}

/// Couleurs vues à l'écran, pour les 64 teintes et les 8 accentuations.
pub fn palette(region: Region, rgb: bool, saturation: f64, hue: f64) -> Vec<[u8; 4]> {
    (0..512).map(|c| {
        // Les puces européennes échangent les accentuations rouge et verte.
        let c = if region == Region::Ntsc { c } else { c & 0x13F | (c >> 6 & 1) << 7 | (c >> 7 & 1) << 6 };
        if rgb { rgb_color(c) } else { composite(c, saturation, hue) }
    }).collect()
}

/// La puce des bornes PlayChoice sort directement du rouge, vert et bleu sur 3 bits.
fn rgb_color(c: usize) -> [u8; 4] {
    #[rustfmt::skip]
    const RGB: [u16; 64] = [
        0o333, 0o014, 0o006, 0o326, 0o403, 0o503, 0o510, 0o420, 0o320, 0o120, 0o031, 0o040, 0o022, 0, 0, 0,
        0o555, 0o036, 0o027, 0o407, 0o507, 0o704, 0o700, 0o630, 0o430, 0o140, 0o040, 0o053, 0o044, 0, 0, 0,
        0o777, 0o357, 0o447, 0o637, 0o707, 0o737, 0o740, 0o750, 0o660, 0o360, 0o070, 0o276, 0o077, 0, 0, 0,
        0o777, 0o567, 0o657, 0o757, 0o747, 0o755, 0o764, 0o772, 0o773, 0o572, 0o473, 0o276, 0o467, 0, 0, 0,
    ];
    let v = RGB[c & 63];
    let level = |shift: u16, tint: usize| if c & tint != 0 { 255 } else { ((v >> shift & 7) * 255 / 7) as u8 };
    [level(6, 0x40), level(3, 0x80), level(0, 0x100), 255]
}

/// Rejoue le signal composite de la puce sur une période de couleur, puis le décode.
fn composite(c: usize, saturation: f64, hue: f64) -> [u8; 4] {
    const LEVELS: [f64; 8] = [0.350, 0.518, 0.962, 1.550, 1.094, 1.506, 1.962, 1.962];
    let color = c & 15;
    let level = if color < 14 { c >> 4 & 3 } else { 1 };
    let ends = [LEVELS[level + if color == 0 { 4 } else { 0 }], LEVELS[level + if color < 13 { 4 } else { 0 }]];
    let wave = |phase: usize, color: usize| (color + phase + 8) % 12 < 6;
    let [mut y, mut i, mut q] = [0.0; 3];
    for phase in 0..12 {
        let mut spot = ends[wave(phase, color) as usize];
        if [(0x40, 12), (0x80, 4), (0x100, 8)].iter().any(|(bit, at)| c & bit != 0 && wave(phase, *at)) {
            spot *= 0.746;
        }
        let v = (spot - 0.518) / (1.962 - 0.518) / 12.0;
        let angle = std::f64::consts::PI / 6.0 * (phase as f64 + hue / 30.0);
        y += v;
        i += v * angle.cos() * saturation;
        q += v * angle.sin() * saturation;
    }
    let out = |v: f64| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [out(y + 0.946882 * i + 0.623557 * q), out(y - 0.274788 * i - 0.635691 * q), out(y - 1.108545 * i + 1.709007 * q), 255]
}
