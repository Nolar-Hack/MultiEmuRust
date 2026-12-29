//! S-DD1 : décompresse les graphismes de Star Ocean et de Street Fighter Alpha 2 pendant leur copie.

use super::Mem;
use emu_core::persist;

/// Code, puis état suivant selon que le symbole probable est sorti ou non.
static EVOLUTION: [(u8, u8, u8); 33] = [
    (0, 25, 25), (0, 2, 1), (0, 3, 1), (0, 4, 2), (0, 5, 3), (1, 6, 4), (1, 7, 5), (1, 8, 6), (1, 9, 7),
    (2, 10, 8), (2, 11, 9), (2, 12, 10), (2, 13, 11), (3, 14, 12), (3, 15, 13), (3, 16, 14), (3, 17, 15), (4, 18, 16),
    (4, 19, 17), (5, 20, 18), (5, 21, 19), (6, 22, 20), (6, 23, 21), (7, 24, 22), (7, 24, 23), (0, 26, 1), (1, 27, 2),
    (2, 28, 4), (3, 29, 8), (4, 30, 12), (5, 31, 16), (6, 32, 18), (7, 24, 22),
];

#[derive(Default)]
struct Decoder {
    at: u32,
    bit: u32,
    /// Répétitions restantes et symbole rare en attente, pour chacun des huit codes.
    run: [u8; 8],
    rare: [bool; 8],
    state: [u8; 32],
    likely: [u8; 32],
    planes: u8,
    context: u8,
    count: u32,
    plane: u32,
    history: [u16; 8],
    second: Option8,
}
persist!(Decoder { at, bit, run, rare, state, likely, planes, context, count, plane, history, second });
#[derive(Default)]
struct Option8 {
    ready: bool,
    v: u8,
}
persist!(Option8 { ready, v });

#[derive(Default)]
pub struct Sdd1 {
    on: u8,
    once: u8,
    banks: [u8; 4],
    address: [u32; 8],
    size: [u16; 8],
    ready: bool,
    d: Decoder,
}
persist!(Sdd1 { on, once, banks, address, size, ready, d });

impl Sdd1 {
    pub fn new() -> Self {
        Self { banks: [0, 1, 2, 3], ..Self::default() }
    }
    pub fn active(&self) -> bool {
        self.on & self.once != 0
    }
    /// Place dans la ROM d'une adresse des banques C0 à FF.
    pub fn rom_at(&self, a: u32) -> usize {
        ((self.banks[(a >> 20 & 3) as usize] as u32 & 15) << 20 | a & 0xFFFFF) as usize
    }
    /// Place dans la ROM d'une banque basse.
    pub fn low_bank(&self, bank: u32) -> u32 {
        let folded = bank & 0x20 != 0 && self.banks[if bank & 0x80 == 0 { 1 } else { 3 }] & 0x80 != 0;
        if folded { bank & 0x1F } else { bank & 0x3F }
    }

    pub fn dma_register(&mut self, r: u32, v: u8) {
        let i = r as usize >> 4 & 7;
        match r & 15 {
            n @ 2..=4 => super::set_byte(&mut self.address[i], n - 2, v),
            5 => self.size[i] = self.size[i] & 0xFF00 | v as u16,
            6 => self.size[i] = self.size[i] & 0xFF | (v as u16) << 8,
            _ => {}
        }
    }
    pub fn read(&self, a: u32, m: &Mem) -> u8 {
        match a & 15 {
            0 => self.on,
            1 => self.once,
            n @ 4..=7 => self.banks[n as usize - 4],
            n => m.rom(0x4800 | n as usize),
        }
    }
    pub fn write(&mut self, a: u32, v: u8) {
        match a & 15 {
            0 => self.on = v,
            1 => self.once = v,
            n @ 4..=7 => self.banks[n as usize - 4] = v & 0x8F,
            _ => {}
        }
    }
    /// Lecture des banques C0 à FF quand un canal est décompressé.
    pub fn stream(&mut self, m: &Mem, a: u32) -> u8 {
        for i in 0..8 {
            if (self.on & self.once) >> i & 1 != 0 && a == self.address[i] {
                if !self.ready {
                    self.start(m, a);
                    self.ready = true;
                }
                let v = self.next(m);
                self.size[i] = self.size[i].wrapping_sub(1);
                if self.size[i] == 0 {
                    self.ready = false;
                    self.once &= !(1 << i);
                }
                return v;
            }
        }
        m.rom(self.rom_at(a))
    }

    fn start(&mut self, m: &Mem, a: u32) {
        let head = m.rom(self.rom_at(a));
        self.d = Decoder { at: a, bit: 4, planes: head & 0xC0, context: head & 0x30, ..Decoder::default() };
        self.d.plane = match head & 0xC0 { 0 => 1, 0x40 => 7, 0x80 => 3, _ => 0 };
    }
    fn next(&mut self, m: &Mem) -> u8 {
        if self.d.planes == 0xC0 {
            return (0..8).fold(0, |v, k| v | self.bit(m) << k);
        }
        if std::mem::take(&mut self.d.second.ready) {
            return self.d.second.v;
        }
        let (mut a, mut b) = (0, 0);
        for k in (0..8).rev() {
            a |= self.bit(m) << k;
            b |= self.bit(m) << k;
        }
        self.d.second = Option8 { ready: true, v: b };
        a
    }

    /// Un bit de tuile, d'après ses voisins déjà sortis.
    fn bit(&mut self, m: &Mem) -> u8 {
        let d = &mut self.d;
        let edge = d.count & 0x7F == 0;
        d.plane = match d.planes {
            0 => d.plane ^ 1,
            0x40 => (d.plane ^ 1) + if edge { 2 } else { 0 } & 7,
            0x80 => d.plane ^ 1 ^ if edge { 2 } else { 0 },
            _ => d.count & 7,
        };
        let i = d.plane as usize;
        let h = d.history[i];
        let context = (d.plane as u16 & 1) << 4 | match d.context {
            0x00 => (h & 0x1C0) >> 5 | h & 1,
            0x10 => (h & 0x180) >> 5 | h & 1,
            0x20 => (h & 0x0C0) >> 5 | h & 1,
            _ => (h & 0x180) >> 5 | h & 3,
        };
        let v = self.guess(m, context as usize);
        self.d.history[i] = h << 1 | v as u16;
        self.d.count = self.d.count.wrapping_add(1);
        v
    }
    fn guess(&mut self, m: &Mem, context: usize) -> u8 {
        let state = self.d.state[context];
        let likely = self.d.likely[context];
        let (code, good, bad) = EVOLUTION[state as usize % 33];
        let i = code as usize;
        if self.d.run[i] == 0 && !self.d.rare[i] {
            let w = self.word(m, code);
            if w & 0x80 != 0 {
                self.d.rare[i] = true;
                // Les bits du mot se lisent à l'envers, et comptent les répétitions qui manquent.
                let n = if code == 0 { 0 } else { w >> (7 - code) & ((1 << code) - 1) };
                self.d.run[i] = (0..code).fold(0, |v, k| v | (!n >> k & 1) << (code - 1 - k));
            } else {
                self.d.run[i] = 1 << code;
            }
        }
        let v = if self.d.run[i] != 0 {
            self.d.run[i] -= 1;
            0
        } else {
            self.d.rare[i] = false;
            1
        };
        if self.d.run[i] == 0 && !self.d.rare[i] {
            if v != 0 {
                if state < 2 {
                    self.d.likely[context] ^= 1;
                }
                self.d.state[context] = bad;
            } else {
                self.d.state[context] = good;
            }
        }
        v ^ likely
    }
    fn word(&mut self, m: &Mem, length: u8) -> u8 {
        let mut v = m.rom(self.rom_at(self.d.at)) << self.d.bit;
        self.d.bit += 1;
        if v & 0x80 != 0 {
            v |= (m.rom(self.rom_at(self.d.at + 1)) as u32 >> (9 - self.d.bit)) as u8;
            self.d.bit += length as u32;
        }
        if self.d.bit & 8 != 0 {
            self.d.at += 1;
            self.d.bit &= 7;
        }
        v
    }
}
