//! Super FX : le processeur graphique de Star Fox et de Yoshi's Island.

use super::{Budget, Mem};
use emu_core::persist;

const Z: u16 = 1 << 1;
const CY: u16 = 1 << 2;
const S: u16 = 1 << 3;
const OV: u16 = 1 << 4;
const GO: u16 = 1 << 5;
const R14: u16 = 1 << 6;
const ALT1: u16 = 1 << 8;
const ALT2: u16 = 1 << 9;
const B: u16 = 1 << 12;
const IRQ: u16 = 1 << 15;

#[derive(Clone, Copy)]
struct Pixels {
    at: u16,
    ready: u8,
    data: [u8; 8],
}
persist!(Pixels { at, ready, data });

pub struct Gsu {
    time: Budget,
    pub irq: bool,
    pipe: u8,
    r: [u16; 16],
    jumped: bool,
    moved: bool,
    sfr: u16,
    pbr: u8,
    rombr: u8,
    rambr: u8,
    cbr: u16,
    scbr: u8,
    scmr: u8,
    colr: u8,
    por: u8,
    cfgr: u8,
    fast: bool,
    ramaddr: u16,
    rom_wait: u32,
    rom_data: u8,
    ram_wait: u32,
    ram_at: u16,
    ram_data: u8,
    src: usize,
    dst: usize,
    cache: Vec<u8>,
    valid: u32,
    pixels: [Pixels; 2],
    /// A lu la ROM ou la mémoire pendant que la console les gardait.
    stall: u8,
}
persist!(Gsu { time, irq, pipe, r, jumped, moved, sfr, pbr, rombr, rambr, cbr, scbr, scmr, colr, por, cfgr, fast, ramaddr, rom_wait, rom_data,
    ram_wait, ram_at, ram_data, src, dst, cache, valid, pixels, stall });

const RON: u8 = 0x10;
const RAN: u8 = 0x08;

impl Gsu {
    pub fn new() -> Self {
        Self {
            time: Budget::default(), irq: false, pipe: 1, r: [0; 16], jumped: false, moved: false, sfr: 0, pbr: 0, rombr: 0, rambr: 0, cbr: 0,
            scbr: 0, scmr: 0, colr: 0, por: 0, cfgr: 0, fast: false, ramaddr: 0, rom_wait: 0, rom_data: 0, ram_wait: 0, ram_at: 0, ram_data: 0,
            src: 0, dst: 0, cache: vec![0; 512], valid: 0, pixels: [Pixels { at: !0, ready: 0, data: [0; 8] }; 2], stall: 0,
        }
    }
    pub fn running(&self) -> bool {
        self.sfr & GO != 0
    }
    pub fn owns_rom(&self) -> bool {
        self.running() && self.scmr & RON != 0
    }

    pub fn run(&mut self, m: &mut Mem, clocks: u32, ratio: u32) {
        self.time.add(clocks, ratio);
        while self.time.left > 0 {
            self.stall &= !self.scmr;
            if !self.running() || self.stall != 0 {
                let n = self.time.left as u32;
                self.step(m, n);
                continue;
            }
            let op = self.pipe;
            self.pipe = self.opcode(m, self.r[15]);
            self.jumped = false;
            self.execute(m, op);
            if std::mem::take(&mut self.moved) {
                self.fetch_rom();
            }
            if !std::mem::take(&mut self.jumped) {
                self.r[15] = self.r[15].wrapping_add(1);
            }
        }
    }

    fn step(&mut self, m: &mut Mem, clocks: u32) {
        self.time.left -= clocks as i64;
        if self.rom_wait != 0 {
            self.rom_wait -= clocks.min(self.rom_wait);
            if self.rom_wait == 0 {
                self.sfr &= !R14;
                self.rom_data = self.read(m, (self.rombr as u32) << 16 | self.r[14] as u32);
            }
        }
        if self.ram_wait != 0 {
            self.ram_wait -= clocks.min(self.ram_wait);
            if self.ram_wait == 0 {
                self.write(m, 0x700000 | (self.rambr as u32) << 16 | self.ram_at as u32, self.ram_data);
            }
        }
    }
    /// Durée d'un accès à la mémoire.
    fn access(&self) -> u32 {
        if self.fast { 5 } else { 6 }
    }
    fn tick(&self) -> u32 {
        if self.fast { 1 } else { 2 }
    }

    fn read(&mut self, m: &Mem, a: u32) -> u8 {
        match a >> 16 {
            0x00..=0x3F => {
                self.stall |= RON & !self.scmr;
                m.rom(((a & 0x3F0000) >> 1 | a & 0x7FFF) as usize)
            }
            0x40..=0x5F => {
                self.stall |= RON & !self.scmr;
                m.rom(a as usize)
            }
            0x70 | 0x71 => {
                self.stall |= RAN & !self.scmr;
                m.ram(a as usize)
            }
            _ => 0,
        }
    }
    fn write(&mut self, m: &mut Mem, a: u32, v: u8) {
        if a >> 17 == 0x38 {
            self.stall |= RAN & !self.scmr;
            m.set(a as usize & 0x1FFFF, v);
        }
    }
    fn opcode(&mut self, m: &mut Mem, a: u16) -> u8 {
        let at = a.wrapping_sub(self.cbr);
        if at < 512 {
            if self.valid >> (at >> 4) & 1 == 0 {
                let line = at & 0xFFF0;
                let from = (self.pbr as u32) << 16 | (self.cbr.wrapping_add(line) & 0xFFF0) as u32;
                for k in 0..16 {
                    self.step(m, self.access());
                    self.cache[line as usize + k] = self.read(m, from + k as u32);
                }
                self.valid |= 1 << (at >> 4);
            } else {
                self.step(m, self.tick());
            }
            return self.cache[at as usize];
        }
        if self.pbr <= 0x5F { self.sync_rom(m) } else { self.sync_ram(m) }
        self.step(m, self.access());
        self.read(m, (self.pbr as u32) << 16 | a as u32)
    }
    fn operand(&mut self, m: &mut Mem) -> u8 {
        let v = self.pipe;
        self.r[15] = self.r[15].wrapping_add(1);
        self.pipe = self.opcode(m, self.r[15]);
        self.jumped = false;
        v
    }

    fn sync_rom(&mut self, m: &mut Mem) {
        if self.rom_wait != 0 { self.step(m, self.rom_wait) }
    }
    fn sync_ram(&mut self, m: &mut Mem) {
        if self.ram_wait != 0 { self.step(m, self.ram_wait) }
    }
    fn fetch_rom(&mut self) {
        self.sfr |= R14;
        self.rom_wait = self.access();
    }
    fn rom_byte(&mut self, m: &mut Mem) -> u8 {
        self.sync_rom(m);
        self.rom_data
    }
    fn load(&mut self, m: &mut Mem, a: u16) -> u8 {
        self.sync_ram(m);
        self.read(m, 0x700000 | (self.rambr as u32) << 16 | a as u32)
    }
    fn load16(&mut self, m: &mut Mem, a: u16) -> u16 {
        u16::from_le_bytes([self.load(m, a), self.load(m, a ^ 1)])
    }
    fn store(&mut self, m: &mut Mem, a: u16, v: u8) {
        self.sync_ram(m);
        (self.ram_wait, self.ram_at, self.ram_data) = (self.access(), a, v);
    }
    fn store16(&mut self, m: &mut Mem, a: u16, v: u16) {
        self.store(m, a, v as u8);
        self.store(m, a ^ 1, (v >> 8) as u8);
    }

    // Tracé.

    fn color(&self, v: u8) -> u8 {
        if self.por & 4 != 0 {
            self.colr & 0xF0 | v >> 4
        } else if self.por & 8 != 0 {
            self.colr & 0xF0 | v & 15
        } else {
            v
        }
    }
    fn plot(&mut self, m: &mut Mem, x: u8, y: u8) {
        let deep = self.scmr & 3 == 3;
        if self.por & 1 == 0 && self.colr & (if deep && self.por & 8 == 0 { 0xFF } else { 15 }) == 0 {
            return;
        }
        let mut c = self.colr;
        if self.por & 2 != 0 && !deep {
            if (x ^ y) & 1 != 0 {
                c >>= 4;
            }
            c &= 15;
        }
        let at = (y as u16) << 5 | x as u16 >> 3;
        if at != self.pixels[0].at {
            self.flush(m, 1);
            self.pixels[1] = self.pixels[0];
            (self.pixels[0].ready, self.pixels[0].at) = (0, at);
        }
        let x = x & 7 ^ 7;
        self.pixels[0].data[x as usize] = c;
        self.pixels[0].ready |= 1 << x;
        if self.pixels[0].ready == 0xFF {
            self.flush(m, 1);
            self.pixels[1] = self.pixels[0];
            self.pixels[0].ready = 0;
        }
    }
    /// Adresse de la rangée de tuile qui contient ce point, et nombre de plans.
    fn tile(&self, x: u8, y: u8) -> (u32, u32) {
        let (x, y) = (x as u32, y as u32);
        let (tx, ty) = (x & 0xF8, y >> 3);
        let height = if self.por & 0x10 != 0 { 3 } else { self.scmr >> 4 & 2 | self.scmr >> 2 & 1 };
        let n = match height {
            0 => (tx << 1) + ty,
            1 => (tx << 1) + (tx >> 1) + ty,
            2 => (tx << 1) + tx + ty,
            _ => ((y & 0x80) << 2) + ((x & 0x80) << 1) + ((y & 0x78) << 1) + ((x & 0x78) >> 3),
        };
        let bpp = [2, 4, 4, 8][self.scmr as usize & 3];
        (0x700000 + n * bpp * 8 + ((self.scbr as u32) << 10) + (y & 7) * 2, bpp)
    }
    fn flush(&mut self, m: &mut Mem, i: usize) {
        let p = self.pixels[i];
        if p.ready == 0 {
            return;
        }
        let (at, bpp) = self.tile((p.at << 3) as u8, (p.at >> 5) as u8);
        for n in 0..bpp {
            let a = at + ((n >> 1) << 4) + (n & 1);
            let mut v = (0..8).fold(0, |v, x| v | (p.data[x] >> n & 1) << x);
            if p.ready != 0xFF {
                self.step(m, self.access());
                v = v & p.ready | self.read(m, a) & !p.ready;
            }
            self.step(m, self.access());
            self.write(m, a, v);
        }
        self.pixels[i].ready = 0;
    }
    fn pick(&mut self, m: &mut Mem, x: u8, y: u8) -> u8 {
        self.flush(m, 1);
        self.flush(m, 0);
        let (at, bpp) = self.tile(x, y);
        (0..bpp).fold(0, |v, n| {
            self.step(m, self.access());
            v | (self.read(m, at + ((n >> 1) << 4) + (n & 1)) >> (x & 7 ^ 7) & 1) << n
        })
    }

    // Instructions.

    fn set(&mut self, n: usize, v: u16) {
        self.r[n] = v;
        self.moved |= n == 14;
        self.jumped |= n == 15;
    }
    fn flag(&mut self, f: u16, on: bool) {
        self.sfr = if on { self.sfr | f } else { self.sfr & !f };
    }
    fn sz(&mut self, v: u16) {
        self.flag(S, v & 0x8000 != 0);
        self.flag(Z, v == 0);
    }
    fn done(&mut self) {
        self.sfr &= !(B | ALT1 | ALT2);
        (self.src, self.dst) = (0, 0);
    }
    /// Range un résultat et ses indicateurs.
    fn result(&mut self, v: u16) {
        self.set(self.dst, v);
        self.sz(v);
        self.done();
    }

    fn execute(&mut self, m: &mut Mem, op: u8) {
        let n = op as usize & 15;
        let (alt1, alt2, with) = (self.sfr & ALT1 != 0, self.sfr & ALT2 != 0, self.sfr & B != 0);
        let s = self.r[self.src];
        // Second opérande : un registre, ou la valeur elle-même.
        let v = if alt2 { n as u16 } else { self.r[n] };
        match op {
            0x00 => {
                if self.cfgr & 0x80 == 0 {
                    self.sfr |= IRQ;
                    self.irq = true;
                }
                self.sfr &= !GO;
                self.pipe = 1;
                self.done();
            }
            0x01 => self.done(),
            0x02 => {
                if self.cbr != self.r[15] & 0xFFF0 {
                    (self.cbr, self.valid) = (self.r[15] & 0xFFF0, 0);
                }
                self.done();
            }
            0x03 => {
                self.flag(CY, s & 1 != 0);
                self.result(s >> 1);
            }
            0x04 => {
                let c = (self.sfr & CY != 0) as u16;
                self.flag(CY, s & 0x8000 != 0);
                self.result(s << 1 | c);
            }
            0x05..=0x0F => {
                let f = self.sfr;
                let less = (f & S != 0) != (f & OV != 0);
                let take = match op {
                    5 => true,
                    6 => !less,
                    7 => less,
                    8 => f & Z == 0,
                    9 => f & Z != 0,
                    10 => f & S == 0,
                    11 => f & S != 0,
                    12 => f & CY == 0,
                    13 => f & CY != 0,
                    14 => f & OV == 0,
                    _ => f & OV != 0,
                };
                let d = self.operand(m) as i8;
                if take {
                    self.set(15, self.r[15].wrapping_add(d as u16));
                }
            }
            0x10..=0x1F => {
                if with {
                    self.set(n, s);
                    self.done();
                } else {
                    self.dst = n;
                }
            }
            0x20..=0x2F => {
                (self.src, self.dst) = (n, n);
                self.sfr |= B;
            }
            0x30..=0x3B => {
                self.ramaddr = self.r[n];
                if alt1 { self.store(m, self.ramaddr, s as u8) } else { self.store16(m, self.ramaddr, s) }
                self.done();
            }
            0x3C => {
                let c = self.r[12].wrapping_sub(1);
                self.set(12, c);
                self.sz(c);
                if c != 0 {
                    self.set(15, self.r[13]);
                }
                self.done();
            }
            0x3D..=0x3F => self.sfr = self.sfr & !B | ((op & 3) as u16) << 8,
            0x40..=0x4B => {
                self.ramaddr = self.r[n];
                let v = if alt1 { self.load(m, self.ramaddr) as u16 } else { self.load16(m, self.ramaddr) };
                self.set(self.dst, v);
                self.done();
            }
            0x4C => {
                let (x, y) = (self.r[1] as u8, self.r[2] as u8);
                if alt1 {
                    let v = self.pick(m, x, y);
                    self.result(v as u16);
                } else {
                    self.plot(m, x, y);
                    self.set(1, self.r[1].wrapping_add(1));
                    self.done();
                }
            }
            0x4D => self.result(s.rotate_left(8)),
            0x4E => {
                if alt1 { self.por = s as u8 & 31 } else { self.colr = self.color(s as u8) }
                self.done();
            }
            0x4F => self.result(!s),
            0x50..=0x5F => {
                let r = s as u32 + v as u32 + (alt1 && self.sfr & CY != 0) as u32;
                self.flag(OV, !(s ^ v) & (v ^ r as u16) & 0x8000 != 0);
                self.flag(CY, r >= 0x10000);
                self.result(r as u16);
            }
            0x60..=0x6F => {
                let v = if alt1 { self.r[n] } else { v };
                let r = s as i32 - v as i32 - (!alt2 && alt1 && self.sfr & CY == 0) as i32;
                self.flag(OV, (s ^ v) & (s ^ r as u16) & 0x8000 != 0);
                self.flag(CY, r >= 0);
                if alt1 && alt2 {
                    self.sz(r as u16);
                    self.done();
                } else {
                    self.result(r as u16);
                }
            }
            0x70 => {
                let v = self.r[7] & 0xFF00 | self.r[8] >> 8;
                self.set(self.dst, v);
                self.flag(OV, v & 0xC0C0 != 0);
                self.flag(S, v & 0x8080 != 0);
                self.flag(CY, v & 0xE0E0 != 0);
                self.flag(Z, v & 0xF0F0 != 0);
                self.done();
            }
            0x71..=0x7F => self.result(s & if alt1 { !v } else { v }),
            0x80..=0x8F => {
                self.result(if alt1 { (s & 0xFF) * (v & 0xFF) } else { (s as i8 as i16 * v as i8 as i16) as u16 });
                if self.cfgr & 0x20 == 0 {
                    self.step(m, self.tick());
                }
            }
            0x90 => {
                self.store16(m, self.ramaddr, s);
                self.done();
            }
            0x91..=0x94 => {
                self.set(11, self.r[15].wrapping_add(n as u16));
                self.done();
            }
            0x95 => self.result(s as i8 as u16),
            0x96 => {
                self.flag(CY, s & 1 != 0);
                self.result((((s as i16) >> 1) as u16).wrapping_add((alt1 && s == 0xFFFF) as u16));
            }
            0x97 => {
                let c = self.sfr & CY != 0;
                self.flag(CY, s & 1 != 0);
                self.result((c as u16) << 15 | s >> 1);
            }
            0x98..=0x9D => {
                if alt1 {
                    self.pbr = self.r[n] as u8 & 0x7F;
                    self.set(15, s);
                    (self.cbr, self.valid) = (s & 0xFFF0, 0);
                } else {
                    self.set(15, self.r[n]);
                }
                self.done();
            }
            0x9E | 0xC0 => {
                let v = if op == 0x9E { s & 0xFF } else { s >> 8 };
                self.result(v);
                self.flag(S, v & 0x80 != 0);
            }
            0x9F => {
                let r = (s as i16 as i32 * self.r[6] as i16 as i32) as u32;
                if alt1 {
                    self.set(4, r as u16);
                }
                self.flag(CY, r & 0x8000 != 0);
                self.result((r >> 16) as u16);
                self.step(m, if self.cfgr & 0x20 != 0 { 3 } else { 7 } * self.tick());
            }
            0xA0..=0xAF | 0xF0..=0xFF => {
                let long = op >= 0xF0;
                let low = self.operand(m) as u16;
                let imm = if long { low | (self.operand(m) as u16) << 8 } else { low };
                if alt1 || alt2 {
                    self.ramaddr = if long { imm } else { imm << 1 };
                }
                if alt1 {
                    let v = self.load16(m, self.ramaddr);
                    self.set(n, v);
                } else if alt2 {
                    self.store16(m, self.ramaddr, self.r[n]);
                } else {
                    self.set(n, if long { imm } else { imm as i8 as u16 });
                }
                self.done();
            }
            0xB0..=0xBF => {
                if with {
                    let v = self.r[n];
                    self.flag(OV, v & 0x80 != 0);
                    self.result(v);
                } else {
                    self.src = n;
                }
            }
            0xC1..=0xCF => self.result(if alt1 { s ^ v } else { s | v }),
            0xD0..=0xDE | 0xE0..=0xEE => {
                let v = if op < 0xE0 { self.r[n].wrapping_add(1) } else { self.r[n].wrapping_sub(1) };
                self.set(n, v);
                self.sz(v);
                self.done();
            }
            0xDF => {
                if !alt2 {
                    let v = self.rom_byte(m);
                    self.colr = self.color(v);
                } else if !alt1 {
                    self.sync_ram(m);
                    self.rambr = s as u8 & 1;
                } else {
                    self.sync_rom(m);
                    self.rombr = s as u8 & 0x7F;
                }
                self.done();
            }
            0xEF => {
                let v = self.rom_byte(m) as u16;
                self.set(self.dst, match (alt2, alt1) {
                    (false, false) => v,
                    (false, true) => v << 8 | s & 0xFF,
                    (true, false) => s & 0xFF00 | v,
                    _ => v as i8 as u16,
                });
                self.done();
            }
        }
    }

    // Registres vus de la console.

    pub fn get(&mut self, a: u32) -> u8 {
        let a = 0x3000 | a & 0x3FF;
        match a {
            0x3100..=0x32FF => self.cache[(a as usize - 0x3100 + self.cbr as usize) & 511],
            0x3000..=0x301F => self.r[a as usize >> 1 & 15].to_le_bytes()[a as usize & 1],
            0x3030 => self.sfr as u8 & 0x7E,
            0x3031 => {
                let v = (self.sfr >> 8) as u8 & 0x9F;
                self.sfr &= !IRQ;
                self.irq = false;
                v
            }
            0x3034 => self.pbr,
            0x3036 => self.rombr,
            0x303B => 4,
            0x303C => self.rambr,
            0x303E => self.cbr as u8,
            0x303F => (self.cbr >> 8) as u8,
            _ => 0,
        }
    }
    pub fn put(&mut self, a: u32, v: u8) {
        let a = 0x3000 | a & 0x3FF;
        match a {
            0x3100..=0x32FF => {
                let at = (a as usize - 0x3100 + self.cbr as usize) & 511;
                self.cache[at] = v;
                if at & 15 == 15 {
                    self.valid |= 1 << (at >> 4);
                }
            }
            0x3000..=0x301F => {
                let n = a as usize >> 1 & 15;
                let r = self.r[n];
                self.r[n] = if a & 1 == 0 { r & 0xFF00 | v as u16 } else { r & 0xFF | (v as u16) << 8 };
                match n {
                    14 => self.fetch_rom(),
                    15 => self.jumped = true,
                    _ => {}
                }
                if a == 0x301F {
                    self.sfr |= GO;
                }
            }
            0x3030 => {
                let was = self.running();
                self.sfr = self.sfr & 0xFF00 | v as u16;
                if was && !self.running() {
                    (self.cbr, self.valid) = (0, 0);
                }
            }
            0x3031 => self.sfr = self.sfr & 0xFF | (v as u16) << 8,
            0x3034 => (self.pbr, self.valid) = (v & 0x7F, 0),
            0x3037 => self.cfgr = v,
            0x3038 => self.scbr = v,
            0x3039 => self.fast = v & 1 != 0,
            0x303A => self.scmr = v,
            _ => {}
        }
    }
}
