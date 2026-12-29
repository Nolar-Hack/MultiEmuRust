//! NEC µPD7725 et µPD96050 : DSP-1 à DSP-4, ST010 et ST011.

use super::Budget;
use emu_core::persist;

#[derive(Clone, Copy, Default)]
struct Flags {
    ov0: bool,
    ov1: bool,
    z: bool,
    c: bool,
    s0: bool,
    s1: bool,
}
persist!(Flags { ov0, ov1, z, c, s0, s1 });

pub struct Nec {
    program: Vec<u32>,
    table: Vec<u16>,
    ram: Vec<u16>,
    ratio: u32,
    time: Budget,
    /// Largeurs du compteur ordinal, du pointeur de table et du pointeur de données.
    masks: [u16; 3],

    stack: [u16; 16],
    pc: u16,
    rp: u16,
    dp: u16,
    sp: u8,
    si: u16,
    so: u16,
    k: i16,
    l: i16,
    m: u16,
    n: u16,
    acc: [u16; 2],
    flags: [Flags; 2],
    tr: u16,
    trb: u16,
    dr: u16,
    sr: u16,
}
persist!(Nec { ram, time, stack, pc, rp, dp, sp, si, so, k, l, m, n, acc, flags, tr, trb, dr, sr });

const RQM: u16 = 0x8000;
const DRS: u16 = 0x1000;
const DRC: u16 = 0x0400;

impl Nec {
    pub fn new(firmware: &[u8], hz: f64) -> Self {
        let big = firmware.len() > 0x2000;
        let (code, data) = firmware.split_at(if big { 0xC000 } else { 0x1800 });
        Self {
            program: code.chunks_exact(3).map(|b| u32::from_le_bytes([b[0], b[1], b[2], 0])).collect(),
            table: data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect(),
            ram: vec![0; 2048], ratio: (hz / (236.25e6 / 11.0) * 65536.0) as u32, time: Budget::default(),
            masks: if big { [0x3FFF, 0x7FF, 0x7FF] } else { [0x7FF, 0x3FF, 0xFF] },
            stack: [0; 16], pc: 0, rp: 0, dp: 0, sp: 0, si: 0, so: 0, k: 0, l: 0, m: 0, n: 0, acc: [0; 2], flags: Default::default(),
            tr: 0, trb: 0, dr: 0, sr: 0,
        }
    }
    pub fn run(&mut self, clocks: u32) {
        self.time.add(clocks, self.ratio);
        while self.time.left > 0 {
            self.time.left -= 1;
            let was = self.pc;
            self.exec();
            if self.pc == was {
                // Attend la console sur place : rien ne changera d'ici là.
                self.time.left = 0;
            }
        }
    }

    fn data(&self) -> u16 {
        self.ram[self.dp as usize]
    }
    fn exec(&mut self) {
        let op = self.program[self.pc as usize];
        self.pc = self.pc + 1 & self.masks[0];
        match op >> 22 {
            0 => self.compute(op),
            1 => {
                self.compute(op);
                self.sp = self.sp.wrapping_sub(1) & 15;
                self.pc = self.stack[self.sp as usize];
            }
            2 => self.jump(op),
            _ => self.load(op >> 6, op & 15),
        }
        let r = self.k as i32 * self.l as i32;
        (self.m, self.n) = ((r >> 15) as u16, (r << 1) as u16);
    }

    fn compute(&mut self, op: u32) {
        let (alu, which) = (op >> 16 & 15, (op >> 15 & 1) as usize);
        let idb = match op >> 4 & 15 {
            0 => self.trb,
            1 => self.acc[0],
            2 => self.acc[1],
            3 => self.tr,
            4 => self.dp,
            5 => self.rp,
            6 => self.table[self.rp as usize],
            7 => 0x8000 - self.flags[0].s1 as u16,
            8 => {
                self.sr |= RQM;
                self.dr
            }
            9 => self.dr,
            10 => self.status(),
            11 | 12 => self.si,
            13 => self.k as u16,
            14 => self.l as u16,
            _ => self.data(),
        };
        if alu != 0 {
            let mut p = match op >> 20 & 3 { 0 => self.data(), 1 => idb, 2 => self.m, _ => self.n };
            let q = self.acc[which];
            let c = self.flags[1 - which].c as u16;
            let mut f = self.flags[which];
            let r = match alu {
                1 => q | p,
                2 => q & p,
                3 => q ^ p,
                4 => q.wrapping_sub(p),
                5 => q.wrapping_add(p),
                6 => q.wrapping_sub(p).wrapping_sub(c),
                7 => q.wrapping_add(p).wrapping_add(c),
                8 | 9 => {
                    p = 1;
                    if alu == 8 { q.wrapping_sub(1) } else { q.wrapping_add(1) }
                }
                10 => !q,
                11 => q >> 1 | q & 0x8000,
                12 => q << 1 | c,
                13 => q << 2 | 3,
                14 => q << 4 | 15,
                _ => q.rotate_left(8),
            };
            (f.z, f.s0) = (r == 0, r & 0x8000 != 0);
            if !f.ov1 {
                f.s1 = f.s0;
            }
            if (4..10).contains(&alu) {
                let carries = q ^ p ^ r;
                let overflow = (q ^ r) & (p ^ if alu & 1 != 0 { r } else { q });
                f.ov0 = overflow & 0x8000 != 0;
                f.ov1 = if f.ov0 && f.ov1 { f.s0 == f.s1 } else { f.ov0 || f.ov1 };
                f.c = (carries ^ overflow) & 0x8000 != 0;
            } else {
                (f.ov0, f.ov1) = (false, false);
                f.c = match alu { 11 => q & 1 != 0, 12 => q >> 15 != 0, _ => false };
            }
            (self.acc[which], self.flags[which]) = (r, f);
        }
        let dst = op & 15;
        self.load(idb as u32, dst);
        if dst != 4 {
            let (high, low) = (self.dp & 0xF0, self.dp);
            self.dp = match op >> 13 & 3 {
                0 => self.dp,
                1 => high + (low + 1 & 15),
                2 => high + (low.wrapping_sub(1) & 15),
                _ => high,
            } ^ ((op >> 9 & 15) << 4) as u16;
        }
        if dst != 5 && op & 0x100 != 0 {
            self.rp = self.rp.wrapping_sub(1) & self.masks[1];
        }
    }

    fn jump(&mut self, op: u32) {
        let to = (self.pc & 0x2000 | ((op & 3) << 11) as u16 | (op >> 2 & 0x7FF) as u16) & self.masks[0];
        let [a, b] = self.flags;
        let low = self.dp & 15;
        let kind = op >> 13 & 0x1FF;
        let test = match kind {
            0 => {
                self.pc = self.so & self.masks[0];
                return;
            }
            0x080..=0x0AF => {
                if kind & 1 != 0 {
                    return;
                }
                let f = if kind & 4 == 0 { a } else { b };
                [f.c, f.z, f.ov0, f.ov1, f.s0, f.s1][(kind as usize - 0x80) >> 3] == (kind & 2 != 0)
            }
            0x0B0 => low == 0,
            0x0B1 => low != 0,
            0x0B2 => low == 15,
            0x0B3 => low != 15,
            0x0B4 | 0x0B8 => true,
            0x0BC => self.sr & RQM == 0,
            0x0BE => self.sr & RQM != 0,
            0x100 | 0x101 | 0x140 | 0x141 => {
                if kind & 0x40 != 0 {
                    self.stack[self.sp as usize] = self.pc;
                    self.sp = self.sp + 1 & 15;
                }
                self.pc = (if kind & 1 != 0 { to | 0x2000 } else { to & !0x2000 }) & self.masks[0];
                return;
            }
            _ => false,
        };
        if test {
            self.pc = to;
        }
    }

    fn load(&mut self, v: u32, dst: u32) {
        let v = v as u16;
        match dst {
            1 => self.acc[0] = v,
            2 => self.acc[1] = v,
            3 => self.tr = v,
            4 => self.dp = v & self.masks[2],
            5 => self.rp = v & self.masks[1],
            6 => {
                self.dr = v;
                self.sr |= RQM;
            }
            7 => self.sr = self.sr & 0x907C | v & !0x907C,
            8 | 9 => self.so = v,
            10 => self.k = v as i16,
            11 => (self.k, self.l) = (v as i16, self.table[self.rp as usize] as i16),
            12 => (self.l, self.k) = (v as i16, self.ram[self.dp as usize | 0x40] as i16),
            13 => self.l = v as i16,
            14 => self.trb = v,
            15 => self.ram[self.dp as usize] = v,
            _ => {}
        }
    }
    fn status(&self) -> u16 {
        // En transferts d'un octet, l'indicateur de moitié reste baissé.
        if self.sr & DRC != 0 { self.sr & !DRS } else { self.sr }
    }

    pub fn read(&mut self, status: bool) -> u8 {
        if status {
            return (self.status() >> 8) as u8;
        }
        if self.sr & DRC == 0 && self.sr & DRS == 0 {
            self.sr |= DRS;
            return self.dr as u8;
        }
        let high = self.sr & DRC == 0;
        self.sr &= !RQM;
        if high {
            self.sr &= !DRS;
            return (self.dr >> 8) as u8;
        }
        self.dr as u8
    }
    pub fn write(&mut self, status: bool, v: u8) {
        if status {
            return;
        }
        if self.sr & DRC == 0 && self.sr & DRS != 0 {
            self.sr &= !(RQM | DRS);
            self.dr = self.dr & 0xFF | (v as u16) << 8;
            return;
        }
        if self.sr & DRC == 0 { self.sr |= DRS } else { self.sr &= !RQM }
        self.dr = self.dr & 0xFF00 | v as u16;
    }
    pub fn ram_read(&self, a: u32) -> u8 {
        self.ram[a as usize >> 1 & 2047].to_le_bytes()[a as usize & 1]
    }
    pub fn ram_write(&mut self, a: u32, v: u8) {
        let w = &mut self.ram[a as usize >> 1 & 2047];
        *w = if a & 1 == 0 { *w & 0xFF00 | v as u16 } else { *w & 0xFF | (v as u16) << 8 };
    }
    /// La mémoire des ST010 et ST011 est sauvegardée par la pile.
    pub fn saved(&self) -> Vec<u8> {
        self.ram.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    pub fn restore(&mut self, data: &[u8]) {
        self.ram.iter_mut().zip(data.chunks_exact(2)).for_each(|(w, b)| *w = u16::from_le_bytes([b[0], b[1]]));
    }
}
