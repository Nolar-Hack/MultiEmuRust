//! SPC7110 : décompression, accès aux données et calculs de Tengai Makyou Zero et de Momotarou Dentetsu.

use super::Mem;
use emu_core::persist;

/// Probabilité, puis état suivant selon le symbole sorti.
static EVOLUTION: [(u8, u8, u8); 53] = [
    (0x5a, 1, 1), (0x25, 2, 6), (0x11, 3, 8), (0x08, 4, 10), (0x03, 5, 12), (0x01, 5, 15), (0x5a, 7, 7),
    (0x3f, 8, 19), (0x2c, 9, 21), (0x20, 10, 22), (0x17, 11, 23), (0x11, 12, 25), (0x0c, 13, 26), (0x09, 14, 28),
    (0x07, 15, 29), (0x05, 16, 31), (0x04, 17, 32), (0x03, 18, 34), (0x02, 5, 35), (0x5a, 20, 20), (0x48, 21, 39),
    (0x3a, 22, 40), (0x2e, 23, 42), (0x26, 24, 44), (0x1f, 25, 45), (0x19, 26, 46), (0x15, 27, 25), (0x11, 28, 26),
    (0x0e, 29, 26), (0x0b, 30, 27), (0x09, 31, 28), (0x08, 32, 29), (0x07, 33, 30), (0x05, 34, 31), (0x04, 35, 33),
    (0x04, 36, 33), (0x03, 37, 34), (0x02, 38, 35), (0x02, 5, 36), (0x58, 40, 39), (0x4d, 41, 47), (0x43, 42, 48),
    (0x3b, 43, 49), (0x34, 44, 50), (0x2e, 45, 51), (0x29, 46, 44), (0x25, 24, 45), (0x56, 48, 47), (0x4f, 49, 47),
    (0x47, 50, 48), (0x41, 51, 49), (0x3c, 52, 50), (0x37, 43, 51),
];

pub struct Spc7110 {
    r: [u8; 64],
    mode: u8,
    address: u32,
    offset: usize,
    tile: [u8; 32],

    prediction: [[u8; 15]; 5],
    swap: [[u8; 15]; 5],
    bpp: u32,
    from: u32,
    bits: u32,
    range: u16,
    input: u16,
    output: u8,
    pixels: u64,
    recent: u64,
    result: u32,
}
persist!(Spc7110 { r, mode, address, offset, tile, prediction, swap, bpp, from, bits, range, input, output, pixels, recent, result });

/// Sépare les bits pairs et impairs.
fn deinterleave(v: u64, bits: u32) -> u32 {
    let mut v = v & ((1 << bits) - 1);
    v = 0x5555_5555_5555_5555 & (v << bits | v >> 1);
    v = 0x3333_3333_3333_3333 & (v | v >> 1);
    v = 0x0F0F_0F0F_0F0F_0F0F & (v | v >> 2);
    v = 0x00FF_00FF_00FF_00FF & (v | v >> 4);
    v = 0x0000_FFFF_0000_FFFF & (v | v >> 8);
    (v | v >> 16) as u32
}
fn to_front(list: u64, nibble: u64) -> u64 {
    for n in (0..64).step_by(4) {
        if list >> n & 15 == nibble {
            let mask = (!15u64) << n;
            return (list & mask).wrapping_add(list << 4 & !mask).wrapping_add(nibble);
        }
    }
    list
}

impl Spc7110 {
    pub fn new() -> Self {
        let mut r = [0; 64];
        (r[0x32], r[0x33]) = (1, 2);
        Self {
            r, mode: 0, address: 0, offset: 0, tile: [0; 32], prediction: [[0; 15]; 5], swap: [[0; 15]; 5], bpp: 1, from: 0, bits: 8, range: 256,
            input: 0, output: 0, pixels: 0, recent: 0, result: 0,
        }
    }
    fn w(&self, i: usize) -> u16 {
        u16::from_le_bytes([self.r[i], self.r[i + 1]])
    }
    fn put(&mut self, i: usize, v: u32, n: usize) {
        self.r[i..i + n].copy_from_slice(&v.to_le_bytes()[..n]);
    }
    pub fn ram_on(&self) -> bool {
        self.r[0x30] & 0x80 != 0
    }
    /// Place dans la ROM d'une adresse des données, qui suivent le premier mébioctet de programme.
    fn data_at(&self, a: u32, len: usize) -> Option<usize> {
        let size = self.r[0x34] & 3;
        if size != 3 && a & 0x400000 != 0 {
            return None;
        }
        let a = a as usize & ((0x100000 << size) - 1);
        let data = len.saturating_sub(0x100000);
        (data != 0).then(|| 0x100000 + a % data)
    }
    /// Place dans la ROM de ce que voit la console dans une de ses quatre fenêtres.
    pub fn window(&self, a: u32, len: usize) -> Option<usize> {
        let block = a >> 20 & 3;
        if block == 0 {
            return Some((a as usize & 0xFFFFF) % len);
        }
        self.data_at((self.r[0x30 + block as usize] as u32 & 7) << 20 | a & 0xFFFFF, len)
    }
    fn data(&self, m: &Mem, a: u32) -> u8 {
        self.data_at(a & 0xFFFFFF, m.rom.len()).map_or(0, |a| m.rom[a])
    }

    // Lecture des données au fil de l'eau.

    fn cursor(&self) -> u32 {
        u32::from_le_bytes([self.r[0x11], self.r[0x12], self.r[0x13], 0])
    }
    fn adjust(&self) -> u32 {
        let v = self.w(0x14);
        if self.r[0x18] & 8 != 0 { v as i16 as u32 } else { v as u32 }
    }
    fn port(&mut self, m: &Mem) {
        let more = if self.r[0x18] & 2 != 0 { self.adjust() } else { 0 };
        self.r[0x10] = self.data(m, self.cursor().wrapping_add(more));
    }
    fn port_next(&mut self, m: &Mem) {
        let mode = self.r[0x18];
        let step = if mode & 1 != 0 { self.w(0x16) } else { 1 };
        let step = if mode & 4 != 0 { step as i16 as u32 } else { step as u32 };
        if mode & 16 == 0 {
            self.put(0x11, self.cursor().wrapping_add(step), 3);
        } else {
            self.put(0x14, self.adjust().wrapping_add(step), 2);
        }
        self.port(m);
    }
    fn port_add(&mut self, m: &Mem, kind: u8) {
        if self.r[0x18] >> 5 == kind {
            self.put(0x11, self.cursor().wrapping_add(self.adjust()), 3);
            self.port(m);
        }
    }

    // Décompression.

    fn begin(&mut self, m: &Mem) {
        if self.mode == 3 {
            return;
        }
        (self.prediction, self.swap) = Default::default();
        (self.bpp, self.from, self.bits, self.range) = (1 << self.mode, self.address, 8, 256);
        self.input = (self.feed(m) as u16) << 8;
        self.input |= self.feed(m) as u16;
        (self.output, self.pixels, self.recent) = (0, 0, 0xFEDC_BA98_7654_3210);
        self.decode(m);
        for _ in 0..if self.r[0x0B] & 2 != 0 { self.w(5) } else { 0 } {
            self.decode(m);
        }
        self.r[0x0C] |= 0x80;
        self.offset = 0;
    }
    fn feed(&mut self, m: &Mem) -> u8 {
        self.from = self.from.wrapping_add(1);
        self.data(m, self.from.wrapping_sub(1))
    }
    fn decode(&mut self, m: &Mem) {
        let bpp = self.bpp;
        for pixel in 0..8u32 {
            let mut map = self.recent;
            let mut diff = 0;
            if bpp > 1 {
                let p = self.pixels;
                let [a, b, c] = if bpp == 2 { [p >> 2 & 3, p >> 14 & 3, p >> 16 & 3] } else { [p & 15, p >> 28 & 15, p >> 32 & 15] };
                if a != b || b != c {
                    diff = match a ^ b ^ c { v if v == a => 1, v if v == b => 2, v if v == c => 3, _ => 4 };
                }
                self.recent = to_front(self.recent, a);
                map = to_front(to_front(to_front(map, c), b), a);
            }
            for plane in 0..bpp {
                let bit = if bpp > 1 { 1 << plane } else { 1 << (pixel & 3) };
                let history = (bit - 1) & self.output as usize;
                let mut set = match bpp { 1 => (pixel >= 4) as usize, 2 => diff, _ => 0 };
                if plane >= 2 && history <= 1 {
                    set = diff;
                }
                let at = bit + history - 1;
                let (odds, likely, rare) = EVOLUTION[self.prediction[set][at] as usize % 53];
                let split = (self.range - odds as u16) & 0xFF;
                let symbol = self.input >= split << 8;
                self.output = self.output << 1 | symbol as u8 ^ self.swap[set][at];
                if symbol {
                    self.range -= split;
                    self.input -= split << 8;
                } else {
                    self.range = split;
                }
                while self.range <= 0x7F {
                    self.prediction[set][at] = if symbol { rare } else { likely };
                    if self.range == 0 {
                        // N'arrive qu'avec des données abîmées.
                        self.range = 0x80;
                    }
                    self.range <<= 1;
                    self.input <<= 1;
                    self.bits -= 1;
                    if self.bits == 0 {
                        self.bits = 8;
                        self.input = self.input.wrapping_add(self.feed(m) as u16);
                    }
                }
                if symbol && odds > 0x55 {
                    self.swap[set][at] ^= 1;
                }
            }
            let mut index = self.output as u64 & ((1 << bpp) - 1);
            if bpp == 1 {
                index ^= self.pixels >> 15 & 1;
            }
            self.pixels = self.pixels << bpp | map >> (4 * index) & 15;
        }
        self.result = match bpp {
            1 => self.pixels as u32,
            2 => deinterleave(self.pixels, 16),
            _ => deinterleave(deinterleave(self.pixels, 32) as u64, 32),
        };
    }
    fn tile_byte(&mut self, m: &Mem) -> u8 {
        if self.r[0x0C] & 0x80 == 0 {
            return 0;
        }
        if self.offset == 0 {
            for row in 0..8 {
                let v = self.result.to_le_bytes();
                match self.bpp {
                    1 => self.tile[row] = v[0],
                    2 => self.tile[row * 2..][..2].copy_from_slice(&v[..2]),
                    _ => {
                        self.tile[row * 2..][..2].copy_from_slice(&v[..2]);
                        self.tile[row * 2 + 16..][..2].copy_from_slice(&v[2..]);
                    }
                }
                for _ in 0..if self.r[0x0B] & 1 != 0 { self.r[7] } else { 1 } {
                    self.decode(m);
                }
            }
        }
        let v = self.tile[self.offset & 31];
        self.offset = (self.offset + 1) & (8 * self.bpp as usize - 1);
        v
    }

    fn multiply(&mut self) {
        let (a, b) = (self.w(0x24), self.w(0x20));
        let v = if self.r[0x2E] & 1 != 0 { (a as i16 as i32 * b as i16 as i32) as u32 } else { a as u32 * b as u32 };
        self.put(0x28, v, 4);
        self.r[0x2F] &= 0x7F;
    }
    fn divide(&mut self) {
        let a = self.w(0x20) as u32 | (self.w(0x22) as u32) << 16;
        let b = self.w(0x26);
        let (q, r) = if b == 0 {
            (0, a)
        } else if self.r[0x2E] & 1 != 0 {
            let (a, b) = (a as i32, b as i16 as i32);
            (a.wrapping_div(b) as u32, a.wrapping_rem(b) as u32)
        } else {
            (a / b as u32, a % b as u32)
        };
        self.put(0x28, q, 4);
        self.put(0x2C, r, 2);
        self.r[0x2F] &= 0x7F;
    }

    pub fn read(&mut self, m: &Mem, a: u32, open: u8) -> u8 {
        let i = match a >> 16 { 0x50 => 0, 0x58 => 8, _ => a as usize & 0x3F };
        match i {
            0 => {
                let n = self.w(9).wrapping_sub(1);
                self.put(9, n as u32, 2);
                self.tile_byte(m)
            }
            8 | 0x19 | 0x1B..=0x1F | 0x35.. | 0x0D..=0x0F => if i == 8 { 0 } else { open },
            0x10 => {
                let v = self.r[0x10];
                self.port_next(m);
                v
            }
            0x1A => {
                self.port_add(m, 3);
                0
            }
            _ => self.r[i],
        }
    }
    /// Renvoie vrai si le plan mémoire a changé.
    pub fn write(&mut self, m: &Mem, a: u32, v: u8) -> bool {
        let i = match a >> 16 { 0x50 => 0, 0x58 => 8, _ => a as usize & 0x3F };
        let mask = match i {
            0 | 8 | 0x0C..=0x10 | 0x19..=0x1F | 0x28..=0x2D | 0x2F | 0x35.. => return false,
            0x0B => 3,
            0x18 => 0x7F,
            0x2E => 1,
            0x30 => 0x87,
            0x31..=0x34 => 7,
            _ => 0xFF,
        };
        self.r[i] = v & mask;
        match i {
            4 => {
                let table = u32::from_le_bytes([self.r[1], self.r[2], self.r[3], 0]).wrapping_add((v as u32) << 2);
                self.mode = self.data(m, table) & 3;
                self.address = (1..4).fold(0, |a, k| a << 8 | self.data(m, table + k) as u32);
            }
            6 => {
                self.r[0x0C] &= 0x7F;
                self.begin(m);
            }
            0x13 | 0x18 => self.port(m),
            0x14 => self.port_add(m, 1),
            0x15 => {
                if self.r[0x18] & 2 != 0 {
                    self.port(m);
                }
                self.port_add(m, 2);
            }
            0x25 => self.multiply(),
            0x27 => self.divide(),
            0x30..=0x34 => return true,
            _ => {}
        }
        false
    }
}
