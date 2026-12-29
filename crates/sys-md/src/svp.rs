//! Puce SVP de Virtua Racing : un Samsung SSP1601 qui calcule les images en 3D.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`). La puce contient un petit programme de
//! démarrage : seul son effet est reproduit, le lancement en 0400 et les trois interruptions.

use emu_core::state::{Persist, StateIo};
use std::cell::Cell;

/// Fréquences de la puce et de l'horloge maîtresse.
const CLOCK: (u64, u64) = (23_000_000, 53_693_175);
const HAVE_ADDRESS: u32 = 1;
const SET: u32 = 2;

// Registre d'état.
const IE: u16 = 1 << 7;
const OP: u16 = 1 << 8;
const MACS: u16 = 1 << 9;
const C: u16 = 1 << 12;
const Z: u16 = 1 << 13;
const V: u16 = 1 << 14;
const N: u16 = 1 << 15;

#[derive(Clone, Copy)]
enum Alu { Sub, Cmp, Add, And, Or, Eor }

pub struct Svp {
    ram: Vec<u16>,
    frames: [u16; 6],
    x: u16,
    y: u16,
    a: u32,
    st: u16,
    stack: u16,
    pc: u16,
    r: [u8; 8],
    irq: u8,
    /// Mémoire de programme, et celle que la puce partage avec la console.
    iram: Vec<u16>,
    dram: Vec<u16>,
    pm: [u16; 5],
    pmc: u32,
    pmac: [[u32; 6]; 2],
    status: u32,
    /// Un transfert vidéo reçoit chaque mot avec un accès de retard.
    late: Cell<u16>,
    time: u64,
    hblank: bool,
}

impl Persist for Svp {
    fn persist(&mut self, s: &mut StateIo) {
        for v in [&mut self.ram, &mut self.iram, &mut self.dram] {
            v.persist(s);
        }
        self.frames.persist(s);
        for v in [&mut self.x, &mut self.y, &mut self.st, &mut self.stack, &mut self.pc, self.late.get_mut()] {
            v.persist(s);
        }
        self.a.persist(s);
        self.r.persist(s);
        self.irq.persist(s);
        self.pm.persist(s);
        self.pmc.persist(s);
        self.pmac.persist(s);
        self.status.persist(s);
        self.time.persist(s);
        self.hblank.persist(s);
    }
}

fn overwrite(d: &mut u16, s: u16) {
    for m in [0xF000, 0xF00, 0xF0, 0xF] {
        if s & m != 0 {
            *d = *d & !m | s & m;
        }
    }
}
fn increment(mode: u32) -> u32 {
    let n = mode >> 11 & 7;
    let step = match n { 0 => return 0, 7 => 128, n => 1 << (n - 1) };
    if mode & 0x8000 != 0 { 0u32.wrapping_sub(step) } else { step }
}

impl Svp {
    pub fn new() -> Self {
        Self {
            ram: vec![0; 512], frames: [0; 6], x: 0, y: 0, a: 0, st: 0, stack: 0, pc: 0x400, r: [0; 8], irq: 0,
            iram: vec![0; 0x400], dram: vec![0; 0x1_0000], pm: [0; 5], pmc: 0, pmac: [[0; 6]; 2], status: 0,
            late: Cell::new(0), time: 0, hblank: false,
        }
    }

    // ---- Côté console

    /// Mémoire partagée, aussi présentée par cases d'image.
    pub fn read(&self, a: u32) -> u16 {
        let at = match a {
            0x39_0000..=0x39_FFFF => a & 0xE002 | (a & 0x7C) << 6 | (a & 0x1F80) >> 5,
            0x3A_0000..=0x3A_FFFF => a & 0xF002 | (a & 0x3C) << 6 | (a & 0xFC0) >> 4,
            0x30_0000..=0x37_FFFF => a,
            _ => return 0xFFFF,
        };
        self.dram[(at >> 1) as usize & 0xFFFF]
    }
    pub fn delay(&self, v: u16) -> u16 {
        self.late.replace(v)
    }
    pub fn write(&mut self, upper: bool, lower: bool, a: u32, v: u16) {
        if a <= 0x37_FFFF {
            let mask = if upper { 0xFF00 } else { 0 } | if lower { 0xFF } else { 0 };
            let d = &mut self.dram[(a >> 1) as usize & 0xFFFF];
            *d = *d & !mask | v & mask;
        }
    }
    pub fn read_io(&mut self, a: u32, open: u16) -> u16 {
        match a {
            0xA1_5000 | 0xA1_5002 => self.pm[3],
            0xA1_5004 => {
                let v = self.pm[0];
                self.pm[0] &= !1;
                v
            }
            _ => open,
        }
    }
    pub fn write_io(&mut self, a: u32, v: u16) {
        if matches!(a, 0xA1_5000 | 0xA1_5002) {
            self.pm[3] = v;
            self.pm[0] |= 2;
        }
    }

    /// Avance jusqu'à cet instant de l'horloge maîtresse.
    pub fn run(&mut self, now: u64, hblank: bool, rom: &[u8]) {
        if hblank != self.hblank {
            self.hblank = hblank;
            self.irq = self.irq & !4 | (hblank as u8) << 2;
        }
        let end = now * CLOCK.0 / CLOCK.1;
        while self.time < end {
            self.interrupt();
            self.step(rom);
        }
    }

    // ---- Mémoires

    fn load(&mut self, a: u16, rom: &[u8]) -> u16 {
        match a {
            0..=0x3FF => {
                self.time += 1;
                self.iram[a as usize]
            }
            0xFC00.. => {
                self.time += 1;
                0
            }
            _ => {
                self.time += 4;
                word(rom, a as usize)
            }
        }
    }
    fn fetch(&mut self, rom: &[u8]) -> u16 {
        let v = self.load(self.pc, rom);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    /// Case visée par un pointeur, qui avance ensuite. `write` ignore la longueur des boucles.
    fn point(&mut self, r: u16, bank: u16, mode: u16, write: bool) -> usize {
        let (r, bank, mode) = (r as usize & 3, bank as usize & 1, mode & 3);
        if r == 3 {
            return bank << 8 | mode as usize;
        }
        let i = &mut self.r[bank << 2 | r];
        let at = bank << 8 | *i as usize;
        let lap = self.st & 7;
        let mask = if write || lap == 0 || mode == 1 { 0xFF } else { (1u16 << lap) as u8 - 1 };
        let next = match mode { 0 => *i, 2 => i.wrapping_sub(1), _ => i.wrapping_add(1) };
        *i = *i & !mask | next & mask;
        at
    }
    fn near(&mut self, op: u16) -> u16 {
        let at = self.point(op, op >> 8, op >> 2, false);
        self.ram[at]
    }
    fn set_near(&mut self, op: u16, v: u16) {
        let at = self.point(op, op >> 8, op >> 2, true);
        self.ram[at] = v;
    }
    fn far(&mut self, op: u16, rom: &[u8]) -> u16 {
        let (r, bank, mode) = (op as usize & 3, op as usize >> 8 & 1, op as usize >> 2 & 3);
        let at = bank << 8 | match (r, mode) { (3, m) => m, (_, 0) => self.r[bank << 2 | r] as usize, _ => return 0 };
        let v = self.load(self.ram[at], rom);
        self.ram[at] = self.ram[at].wrapping_add(1);
        v
    }

    // ---- Registres

    fn product(&self) -> u32 {
        ((self.x as i16 as i32 * self.y as i16 as i32) as u32) << (self.st & MACS == 0) as u32
    }
    fn push(&mut self, v: u16) {
        if self.stack >= 6 {
            self.stack = 0;
        }
        self.frames[self.stack as usize] = v;
        self.stack += 1;
    }
    fn get(&mut self, r: u16, rom: &[u8]) -> u16 {
        match r & 15 {
            0 => 0xFFFF,
            1 => self.x,
            2 => self.y,
            3 => (self.a >> 16) as u16,
            4 => self.st,
            5 => {
                self.stack = if self.stack == 0 || self.stack > 6 { 5 } else { self.stack - 1 };
                self.frames[self.stack as usize]
            }
            6 => self.pc,
            7 => (self.product() >> 16) as u16,
            15 => {
                self.status &= !(HAVE_ADDRESS | SET);
                self.a as u16
            }
            r => self.outside(r as usize - 8, rom),
        }
    }
    fn set(&mut self, r: u16, v: u16) {
        match r & 15 {
            1 => self.x = v,
            2 => self.y = v,
            3 => self.a = self.a & 0xFFFF | (v as u32) << 16,
            4 => self.st = v,
            5 => self.push(v),
            6 => self.pc = v,
            15 => self.a = self.a & 0xFFFF_0000 | v as u32,
            r @ 8..=14 => self.set_outside(r as usize - 8, v),
            _ => {}
        }
    }

    /// Un registre sert de fenêtre sur les grandes mémoires une fois son adresse posée.
    fn window(&mut self, way: usize, r: usize) -> Option<bool> {
        if self.status & SET != 0 {
            self.pmac[way][r] = self.pmc;
            self.status &= !SET;
            return Some(false);
        }
        self.status &= !HAVE_ADDRESS;
        (r == 4 || self.st & 0x60 != 0).then_some(true)
    }
    fn outside(&mut self, r: usize, rom: &[u8]) -> u16 {
        match r {
            0..=4 => match self.window(0, r) {
                Some(false) => 0,
                Some(true) => {
                    let p = self.pmac[0][r];
                    let (at, mode) = (p as usize & 0xFFFF, p >> 16);
                    let mut v = 0;
                    if mode & 0xFFF0 == 0x800 {
                        v = word(rom, at | (mode as usize & 15) << 16);
                        self.pmac[0][r] = p.wrapping_add(1);
                    } else if mode & 0x47FF == 0x18 {
                        v = self.dram[at];
                        self.pmac[0][r] = p.wrapping_add(increment(mode));
                    }
                    self.pmc = self.pmac[0][r];
                    v
                }
                None => {
                    let v = self.pm[r];
                    if r == 0 {
                        self.pm[0] &= !2;
                    }
                    v
                }
            },
            6 if self.status & HAVE_ADDRESS != 0 => {
                self.status = self.status & !HAVE_ADDRESS | SET;
                let v = self.pmc as u16;
                v << 4 | v >> 4 & 15
            }
            6 => {
                self.status |= HAVE_ADDRESS;
                self.pmc as u16
            }
            _ => 0,
        }
    }
    fn set_outside(&mut self, r: usize, v: u16) {
        match r {
            0..=4 => match self.window(1, r) {
                Some(false) => {}
                Some(true) => {
                    let p = self.pmac[1][r];
                    let (at, mode) = (p as usize & 0xFFFF, p >> 16);
                    let boxes = mode & 0xFBFF == 0x4018;
                    if mode & 0x43FF == 0x18 || boxes {
                        let d = &mut self.dram[at];
                        if mode & 0x400 != 0 { overwrite(d, v) } else { *d = v }
                        let step = if !boxes { increment(mode) } else if at & 1 != 0 { 31 } else { 1 };
                        self.pmac[1][r] = p.wrapping_add(step);
                    } else if mode & 0x47FF == 0x1C {
                        self.iram[at & 0x3FF] = v;
                        self.pmac[1][r] = p.wrapping_add(increment(mode));
                    }
                    self.pmc = self.pmac[1][r];
                }
                None => {
                    if r == 3 {
                        self.pm[0] |= 1;
                    }
                    self.pm[r] = v;
                }
            },
            6 if self.status & HAVE_ADDRESS != 0 => {
                self.status = self.status & !HAVE_ADDRESS | SET;
                self.pmc = self.pmc & 0xFFFF | (v as u32) << 16;
            }
            6 => {
                self.status |= HAVE_ADDRESS;
                self.pmc = self.pmc & 0xFFFF_0000 | v as u32;
            }
            _ => {}
        }
    }

    // ---- Calcul

    fn sign(&mut self, v: u32) {
        self.st = self.st & !(Z | N) | if v == 0 { Z } else { 0 } | if v >> 31 != 0 { N } else { 0 };
    }
    fn alu(&mut self, op: Alu, s: u32) {
        let a = self.a;
        let (mut v, over) = match op {
            Alu::Add => {
                let v = a.wrapping_add(s);
                (v, Some((a ^ v) & (s ^ v)))
            }
            Alu::Sub | Alu::Cmp => {
                let v = a.wrapping_sub(s);
                (v, Some((a ^ v) & (s ^ a)))
            }
            Alu::And => (a & s, None),
            Alu::Or => (a | s, None),
            Alu::Eor => (a ^ s, None),
        };
        if let Some(over) = over {
            let carry = (a ^ s ^ v ^ over) >> 31 != 0;
            self.st = self.st & !(C | V) | if carry { C } else { 0 } | if over >> 31 != 0 { V } else { 0 };
            if self.st & OP != 0 && over >> 31 != 0 && !matches!(op, Alu::Cmp) {
                v = if matches!(op, Alu::Add) { 0x7FFF_FFFF } else { 0x8000_0000 };
            }
        }
        self.sign(v);
        if !matches!(op, Alu::Cmp) {
            self.a = v;
        }
    }
    fn test(&self, op: u16) -> bool {
        let want = op >> 8 & 1 != 0;
        let bit = match op >> 4 & 7 { 0 => return !want, 1 => return false, 2 => 5, 3 => 6, n => n + 8 };
        (self.st >> bit & 1 != 0) == want
    }
    fn operands(&mut self, op: u16) {
        let at = self.point(op, 0, op >> 2, false);
        self.x = self.ram[at];
        let at = self.point(op >> 4, 1, op >> 6, false);
        self.y = self.ram[at];
    }

    fn interrupt(&mut self) {
        if self.irq == 0 || self.st & IE == 0 {
            return;
        }
        self.st &= !IE;
        self.push(self.pc);
        let n = self.irq.trailing_zeros() as u16;
        self.irq &= self.irq - 1;
        self.pc = 0x3F8 + n * 2;
    }

    fn step(&mut self, rom: &[u8]) {
        let op = self.fetch(rom);
        let (low, high) = (op & 15, op >> 4 & 15);
        let register = (op & 3 | op >> 6 & 4) as usize;
        match op >> 9 {
            0 if op == 0 => {}
            0 if (high, low) == (3, 7) => self.a = self.product(),
            0 => {
                let v = self.get(low, rom);
                self.set(high, v);
            }
            1 => {
                let v = self.near(op);
                self.set(high, v);
            }
            2 => {
                let v = self.get(high, rom);
                self.set_near(op, v);
            }
            3 => self.set(3, self.ram[op as usize & 0x1FF]),
            4 => {
                let v = self.fetch(rom);
                self.set(high, v);
            }
            5 => {
                let v = self.far(op, rom);
                self.set(high, v);
            }
            6 => {
                let v = self.fetch(rom);
                self.set_near(op, v);
            }
            7 => self.ram[op as usize & 0x1FF] = (self.a >> 16) as u16,
            9 => self.set(high, self.r[register] as u16),
            0xA => self.r[register] = self.get(high, rom) as u8,
            0xC..=0xF => self.r[op as usize >> 8 & 7] = op as u8,
            0x24 => {
                let to = self.fetch(rom);
                if self.test(op) {
                    self.push(self.pc);
                    self.pc = to;
                }
            }
            0x25 => {
                let v = self.load((self.a >> 16) as u16, rom);
                self.set(high, v);
            }
            0x26 => {
                let to = self.fetch(rom);
                if self.test(op) {
                    self.pc = to;
                }
            }
            0x48 if self.test(op) => {
                self.a = match op & 7 {
                    2 => (self.a as i32 >> 1) as u32,
                    3 => self.a << 1,
                    6 => 0u32.wrapping_sub(self.a),
                    7 => (self.a as i32).wrapping_abs() as u32,
                    _ => return,
                };
                self.sign(self.a);
            }
            0x1B => {
                self.a = self.a.wrapping_sub(self.product());
                self.sign(self.a);
                self.operands(op);
            }
            0x4B => {
                self.a = self.a.wrapping_add(self.product());
                self.sign(self.a);
                self.operands(op);
            }
            0x5B => {
                self.a = 0;
                self.st = self.st & !(C | V | N) | Z;
                self.operands(op);
            }
            n => {
                let alu = match n >> 4 { 1 => Alu::Sub, 3 => Alu::Cmp, 4 => Alu::Add, 5 => Alu::And, 6 => Alu::Or, 7 => Alu::Eor, _ => return };
                let v = match n & 15 {
                    0 if low == 3 => return self.alu(alu, self.a),
                    0 if low == 7 => return self.alu(alu, self.product()),
                    0 => self.get(low, rom),
                    1 => self.near(op),
                    3 => self.ram[op as usize & 0x1FF],
                    4 => self.fetch(rom),
                    5 => self.far(op, rom),
                    9 => self.r[register] as u16,
                    0xC => op & 0xFF,
                    _ => return,
                };
                self.alu(alu, (v as u32) << 16);
            }
        }
    }
}

fn word(rom: &[u8], at: usize) -> u16 {
    rom.get(at * 2..at * 2 + 2).map_or(0xFFFF, |w| u16::from_be_bytes([w[0], w[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_program() {
        // ldi x,3 ; ldi y,-2 ; ld a,p ; add a,00050000 ; ldi (r1+),7 ; boucle sur place.
        let code = [0x0810u16, 3, 0x0820, 0xFFFE, 0x0037, 0x8800, 5, 0x0C0D, 7, 0x4C00, 0x409];
        let mut rom = vec![0; 0x2000];
        rom[0x800..][..22].copy_from_slice(&code.map(u16::to_be_bytes).concat());
        let mut s = Svp::new();
        s.run(2000, false, &rom);
        assert_eq!((s.a, s.st & (C | V | N | Z)), (0x4_FFF4, C));
        assert_eq!((s.ram[0], s.r[1], s.pc), (7, 1, 0x409));
    }
}
