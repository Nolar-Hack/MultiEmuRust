//! Cx4 (Hitachi HG51B) : le calculateur 3D de Mega Man X2 et X3.

use super::{Budget, Mem, byte, set_byte};
use emu_core::persist;

static CONSTANTS: &[u8] = include_bytes!("../firmware/cx4.rom");

pub struct Cx4 {
    program: Vec<u16>,
    ram: Vec<u8>,
    time: Budget,

    pb: u16,
    pc: u8,
    n: bool,
    z: bool,
    c: bool,
    v: bool,
    i: bool,
    a: u32,
    p: u16,
    mul: u64,
    mdr: u32,
    rom: u32,
    buffer: u32,
    mar: u32,
    dpr: u32,
    r: [u32; 16],
    stack: [u16; 8],

    lock: bool,
    halt: bool,
    no_irq: bool,
    pub irq: bool,
    rom_select: bool,
    vector: [u8; 32],
    wait: [u8; 2],
    suspend: Option2,
    page: u8,
    load: bool,
    preload: bool,
    locked: [bool; 2],
    cached: [u32; 2],
    base: u32,
    start_pb: u32,
    start_pc: u8,
    copy: bool,
    /// Une longue opération n'a pas fini de prendre son temps.
    long: bool,
    source: u32,
    target: u32,
    length: u32,
    bus: u8,
    bus_left: u32,
    bus_at: u32,
}
persist!(Cx4 { program, ram, time, pb, pc, n, z, c, v, i, a, p, mul, mdr, rom, buffer, mar, dpr, r, stack, lock, halt, no_irq, irq,
    rom_select, vector, wait, suspend, page, load, preload, locked, cached, base, start_pb, start_pc, copy, long, source, target, length,
    bus, bus_left, bus_at });

#[derive(Default)]
struct Option2 {
    on: bool,
    left: u32,
}
persist!(Option2 { on, left });

const RATIO: u32 = (20.0e6 / (236.25e6 / 11.0) * 65536.0) as u32;
const M: u32 = 0xFF_FFFF;

fn is_rom(a: u32) -> bool {
    a & 0x408000 == 0x8000 || a & 0xC00000 == 0xC00000
}
fn is_ram(a: u32) -> bool {
    a & 0xF88000 == 0x700000
}

impl Cx4 {
    pub fn new() -> Self {
        Self {
            program: vec![0; 512], ram: vec![0; 0xC00], time: Budget::default(), pb: 0, pc: 0, n: false, z: false, c: false, v: false,
            i: false, a: 0, p: 0, mul: 0, mdr: 0, rom: 0, buffer: 0, mar: 0, dpr: 0, r: [0; 16], stack: [0; 8], lock: false, halt: true,
            no_irq: false, irq: false, rom_select: true, vector: [0; 32], wait: [3; 2], suspend: Option2::default(), page: 0, load: false,
            preload: false, locked: [false; 2], cached: [0; 2], base: 0, start_pb: 0, start_pc: 0, copy: false, long: false, source: 0,
            target: 0, length: 0, bus: 0, bus_left: 0, bus_at: 0,
        }
    }

    pub fn run(&mut self, m: &mut Mem, clocks: u32) {
        self.time.add(clocks, RATIO);
        while self.time.left > 0 {
            self.long = false;
            if self.lock || self.halt && !self.load && !self.copy && !self.suspend.on {
                self.step(m, self.time.left as u32);
            } else if self.suspend.on {
                if self.suspend.left == 0 {
                    self.step(m, self.time.left as u32);
                } else {
                    self.step(m, self.suspend.left);
                    self.suspend = Option2::default();
                }
            } else if self.load {
                self.cache(m);
            } else if self.copy {
                self.dma(m);
            } else {
                self.execute(m);
            }
        }
    }
    fn step(&mut self, m: &mut Mem, clocks: u32) {
        self.time.left -= clocks as i64;
        if self.bus != 0 {
            if self.bus_left > clocks {
                self.bus_left -= clocks;
            } else {
                self.bus_left = 0;
                match std::mem::take(&mut self.bus) {
                    1 => self.mdr = self.read(m, self.bus_at) as u32,
                    _ => self.write(m, self.bus_at, self.mdr as u8),
                }
            }
        }
    }
    fn halt(&mut self) {
        self.halt = true;
        if !self.no_irq {
            (self.i, self.irq) = (true, true);
        }
    }
    fn cost(&self, a: u32) -> u32 {
        if is_rom(a) { 1 + self.wait[0] as u32 } else if is_ram(a) { 1 + self.wait[1] as u32 } else { 0 }
    }

    fn cache(&mut self, m: &mut Mem) -> bool {
        let at = self.base + self.pb as u32 * 512 & M;
        self.load = false;
        if !std::mem::take(&mut self.preload) {
            if self.cached[self.page as usize] == at {
                return true;
            }
            self.page ^= 1;
            if self.cached[self.page as usize] == at {
                return true;
            }
            if self.locked[self.page as usize] {
                self.page ^= 1;
            }
            if self.locked[self.page as usize] {
                return false;
            }
        }
        self.cached[self.page as usize] = at;
        for k in 0..256 {
            let word = [0, 1].map(|b| {
                self.step(m, self.cost(at + k * 2 + b));
                self.read(m, at + k * 2 + b)
            });
            self.program[self.page as usize * 256 + k as usize] = u16::from_le_bytes(word);
        }
        self.long = true;
        true
    }
    fn dma(&mut self, m: &mut Mem) {
        for k in 0..self.length {
            let (from, to) = (self.source + k & M, self.target + k & M);
            if is_rom(from) && is_rom(to) || is_ram(from) && is_ram(to) {
                self.lock = true;
                return;
            }
            self.step(m, self.cost(from));
            let v = self.read(m, from);
            self.step(m, self.cost(to));
            self.write(m, to, v);
        }
        (self.copy, self.long) = (false, true);
    }
    fn busy(&self) -> bool {
        self.load || self.copy || self.bus_left != 0 || self.long && self.time.left < 0
    }

    fn advance(&mut self, m: &mut Mem) {
        self.pc = self.pc.wrapping_add(1);
        if self.pc == 0 {
            if self.page == 1 {
                return self.halt();
            }
            self.page = 1;
            if self.locked[1] {
                return self.halt();
            }
            self.pb = self.p;
            if !self.cache(m) {
                self.halt();
            }
        }
    }

    fn reg(&mut self, r: usize) -> u32 {
        match r {
            0x01 => (self.mul >> 24) as u32 & M,
            0x02 => self.mul as u32 & M,
            0x03 => self.mdr,
            0x08 => self.rom,
            0x0C => self.buffer,
            0x13 => self.mar,
            0x1C => self.dpr,
            0x20 => self.pc as u32,
            0x28 => self.p as u32,
            0x2E | 0x2F => {
                (self.bus, self.bus_left, self.bus_at) = (1, self.wait[r & 1] as u32, self.mar);
                0
            }
            0x50..=0x5F => [
                0, 0xFFFFFF, 0x00FF00, 0xFF0000, 0x00FFFF, 0xFFFF00, 0x800000, 0x7FFFFF, 0x008000, 0x007FFF, 0xFF7FFF, 0xFFFF7F, 0x010000,
                0xFEFFFF, 0x000100, 0x00FEFF,
            ][r & 15],
            0x60.. => self.r[r & 15],
            _ => 0,
        }
    }
    fn set_reg(&mut self, r: usize, v: u32) {
        match r {
            0x01 => self.mul = self.mul & M as u64 | (v as u64) << 24,
            0x02 => self.mul = self.mul & !(M as u64) | v as u64,
            0x03 => self.mdr = v,
            0x08 => self.rom = v,
            0x0C => self.buffer = v,
            0x13 => self.mar = v,
            0x1C => self.dpr = v,
            0x20 => self.pc = v as u8,
            0x28 => self.p = v as u16 & 0x7FFF,
            0x2E | 0x2F => (self.bus, self.bus_left, self.bus_at) = (2, self.wait[r & 1] as u32, self.mar),
            0x60.. => self.r[r & 15] = v,
            _ => {}
        }
    }
    fn nz(&mut self, v: u32) -> u32 {
        let v = v & M;
        (self.n, self.z) = (v & 0x800000 != 0, v == 0);
        v
    }
    fn add(&mut self, x: u32, y: u32) -> u32 {
        let z = x + y;
        self.c = z > M;
        self.v = !(x ^ y) & (x ^ z) & 0x800000 != 0;
        self.nz(z)
    }
    fn sub(&mut self, x: u32, y: u32) -> u32 {
        let z = x.wrapping_sub(y);
        self.c = x >= y;
        self.v = !(x ^ y) & (x ^ z) & 0x800000 != 0;
        self.nz(z)
    }
    fn data_at(&self, a: u32) -> usize {
        let a = a as usize & 0xFFF;
        if a >= 0xC00 { a - 0x400 } else { a }
    }

    fn execute(&mut self, m: &mut Mem) {
        if !self.cache(m) {
            return self.halt();
        }
        let op = self.program[self.page as usize * 256 + self.pc as usize] as u32;
        self.advance(m);
        self.step(m, 1);
        let (group, sub, low) = (op >> 10, op >> 8 & 3, op & 0xFF);
        // Un registre dans les codes pairs, une valeur dans les codes impairs.
        let shifted = (self.a << [0, 1, 8, 16][sub as usize]) & M;
        match group {
            2..=6 | 10..=14 => {
                let take = match group & 7 { 2 => true, 3 => self.z, 4 => self.c, 5 => self.n, _ => self.v };
                if take {
                    if group >= 10 {
                        self.stack.rotate_right(1);
                        self.stack[0] = self.pb << 8 | self.pc as u16;
                    }
                    if sub & 2 != 0 {
                        self.pb = self.p;
                    }
                    self.pc = low as u8;
                    self.step(m, 2);
                }
            }
            7 => {
                if self.bus != 0 {
                    self.step(m, self.bus_left);
                }
            }
            9 => {
                if [self.v, self.c, self.z, self.n][sub as usize] == (op & 1 != 0) {
                    self.advance(m);
                    self.step(m, 1);
                }
            }
            15 => {
                let to = std::mem::take(&mut self.stack[0]);
                self.stack.rotate_left(1);
                (self.pb, self.pc) = (to >> 8, to as u8);
                self.step(m, 2);
            }
            16 => self.mar = self.mar + 1 & M,
            18..=21 | 32..=37 | 40..=47 => {
                let v = if group & 1 != 0 { low } else { self.reg(op as usize & 0x7F) };
                match group & !1 {
                    18 => _ = self.sub(v, shifted),
                    20 => _ = self.sub(shifted, v),
                    32 => self.a = self.add(shifted, v),
                    34 => self.a = self.sub(v, shifted),
                    36 => self.a = self.sub(shifted, v),
                    40 => self.a = self.nz(!shifted ^ v),
                    42 => self.a = self.nz(shifted ^ v),
                    44 => self.a = self.nz(shifted & v),
                    _ => self.a = self.nz(shifted | v),
                }
            }
            22 => match sub {
                1 => self.a = self.nz(self.a as i8 as u32),
                2 => self.a = self.nz(self.a as i16 as u32),
                _ => {}
            },
            24 | 25 => {
                let v = if group == 25 { low } else if sub == 3 { self.r[op as usize & 15] } else { self.reg(op as usize & 0x7F) };
                match sub {
                    0 => self.a = v,
                    1 => self.mdr = v,
                    2 => self.mar = v,
                    _ => self.p = v as u16 & 0x7FFF,
                }
            }
            26 | 27 | 58 | 59 if sub < 3 => {
                let at = self.data_at(if group & 1 == 0 { self.a } else { self.dpr + low });
                if group < 32 { set_byte(&mut self.buffer, sub, self.ram[at]) } else { self.ram[at] = byte(self.buffer, sub) }
            }
            28 | 29 => {
                let at = (if group == 28 { self.a } else { op } & 0x3FF) as usize * 3;
                self.rom = u32::from_le_bytes([CONSTANTS[at], CONSTANTS[at + 1], CONSTANTS[at + 2], 0]);
            }
            31 => match sub {
                0 => self.p = self.p & 0x7F00 | low as u16,
                1 => self.p = self.p & 0xFF | (low as u16 & 0x7F) << 8,
                _ => {}
            },
            38 | 39 => {
                let v = if group == 39 { low } else { self.reg(op as usize & 0x7F) };
                let signed = |v: u32| ((v << 8) as i32 >> 8) as i64;
                self.mul = (signed(self.a) * signed(v)) as u64 & 0xFFFF_FFFF_FFFF;
            }
            48..=55 => {
                let s = if group & 1 != 0 { op } else { self.reg(op as usize & 0x7F) } & 31;
                let s = if s > 24 { 0 } else { s };
                let a = self.a;
                self.a = self.nz(match group >> 1 & 3 {
                    0 => a >> s,
                    1 => ((a << 8) as i32 >> 8 >> s) as u32,
                    2 => a >> s | ((a as u64) << (24 - s)) as u32,
                    _ => a << s,
                });
            }
            56 if sub < 2 => self.set_reg(op as usize & 0x7F, if sub == 0 { self.a } else { self.mdr }),
            60 => std::mem::swap(&mut self.a, &mut self.r[op as usize & 15]),
            62 => (self.a, self.p, self.buffer, self.dpr) = (0, 0, 0, 0),
            63 => self.halt(),
            _ => {}
        }
    }

    fn read(&mut self, m: &mut Mem, a: u32) -> u8 {
        if is_rom(a) {
            m.rom(((a & 0x3F0000) >> 1 | a & 0x7FFF) as usize)
        } else if is_ram(a) {
            m.ram(((a & 0x70000) >> 1 | a & 0x7FFF) as usize)
        } else {
            self.get(a, 0)
        }
    }
    fn write(&mut self, m: &mut Mem, a: u32, v: u8) {
        if is_ram(a) {
            m.set(((a & 0x70000) >> 1 | a & 0x7FFF) as usize, v);
        } else {
            self.set(a, v);
        }
    }
    /// Accès de la console aux vecteurs pendant que la puce occupe la ROM.
    pub fn stolen(&mut self, a: u32) -> Option<u8> {
        self.busy().then(|| if a & 0xFFC0 == 0xFFC0 { self.get_io(0x7F40 | a & 0x3F) } else { 0 })
    }
    pub fn get(&mut self, a: u32, open: u8) -> u8 {
        if a & 0x40E000 != 0x6000 {
            return open;
        }
        if a & 0xC00 == 0xC00 { self.get_io(0x7C00 | a & 0x3FF) } else { self.ram[a as usize & 0xFFF] }
    }
    pub fn set(&mut self, a: u32, v: u8) {
        if a & 0x40E000 != 0x6000 {
            return;
        }
        if a & 0xC00 == 0xC00 { self.set_io(0x7C00 | a & 0x3FF, v) } else { self.ram[a as usize & 0xFFF] = v }
    }
    fn get_io(&mut self, a: u32) -> u8 {
        match a {
            0x7F40..=0x7F42 => byte(self.source, a - 0x7F40),
            0x7F43..=0x7F44 => byte(self.length, a - 0x7F43),
            0x7F45..=0x7F47 => byte(self.target, a - 0x7F45),
            0x7F48 => self.page,
            0x7F49..=0x7F4B => byte(self.base, a - 0x7F49),
            0x7F4C => self.locked[0] as u8 | (self.locked[1] as u8) << 1,
            0x7F4D..=0x7F4E => byte(self.start_pb, a - 0x7F4D),
            0x7F4F => self.start_pc,
            0x7F50 => self.wait[1] | self.wait[0] << 4,
            0x7F51 => self.no_irq as u8,
            0x7F52 => self.rom_select as u8,
            0x7F53..=0x7F57 | 0x7F59 | 0x7F5B..=0x7F5F => {
                let busy = self.busy();
                self.suspend.on as u8 | (self.i as u8) << 1 | ((busy || !self.halt) as u8) << 6 | (busy as u8) << 7
            }
            0x7F60..=0x7F7F => self.vector[a as usize & 31],
            0x7F80..=0x7FAF | 0x7FC0..=0x7FEF => byte(self.r[(a as usize & 63) / 3], (a & 63) % 3),
            _ => 0,
        }
    }
    fn set_io(&mut self, a: u32, v: u8) {
        match a {
            0x7F40..=0x7F42 => set_byte(&mut self.source, a - 0x7F40, v),
            0x7F43..=0x7F44 => set_byte(&mut self.length, a - 0x7F43, v),
            0x7F45..=0x7F47 => {
                set_byte(&mut self.target, a - 0x7F45, v);
                self.copy |= a == 0x7F47 && self.halt;
            }
            0x7F48 => {
                self.page = v & 1;
                if self.halt {
                    self.pb = self.start_pb as u16 & 0x7FFF;
                    (self.preload, self.load) = (true, true);
                }
            }
            0x7F49..=0x7F4B => set_byte(&mut self.base, a - 0x7F49, v),
            0x7F4C => self.locked = [v & 1 != 0, v & 2 != 0],
            0x7F4D..=0x7F4E => set_byte(&mut self.start_pb, a - 0x7F4D, v),
            0x7F4F => {
                self.start_pc = v;
                if self.halt {
                    (self.halt, self.pb, self.pc) = (false, self.start_pb as u16 & 0x7FFF, v);
                }
            }
            0x7F50 => self.wait = [v >> 4 & 7, v & 7],
            0x7F51 => {
                self.no_irq = v & 1 != 0;
                if self.no_irq {
                    (self.i, self.irq) = (false, false);
                }
            }
            0x7F52 => self.rom_select = v & 1 != 0,
            0x7F53 => (self.lock, self.halt) = (false, true),
            0x7F55..=0x7F5C => self.suspend = Option2 { on: true, left: (a - 0x7F55) * 32 },
            0x7F5D => self.suspend.on = false,
            0x7F5E => self.i = false,
            0x7F60..=0x7F7F => self.vector[a as usize & 31] = v,
            0x7F80..=0x7FAF | 0x7FC0..=0x7FEF => set_byte(&mut self.r[(a as usize & 63) / 3], (a & 63) % 3, v),
            _ => {}
        }
    }
}
