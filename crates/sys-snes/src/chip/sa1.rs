//! SA-1 : un second processeur, trois fois plus rapide, avec sa mémoire et ses copies.

use super::{Budget, Mem, byte, set_byte};
use cpu_65816::{Bus, Cpu, I};
use emu_core::persist;

struct Regs {
    iram: Vec<u8>,
    h: u32,
    v: u32,
    lines: u32,
    line: u32,
    convert: bool,

    // État de l'interruption en cours.
    pending: bool,
    wake: bool,
    vector: u32,

    message: u8,
    reset: bool,
    ready: bool,
    cmessage: u8,
    ivsw: bool,
    nvsw: bool,
    /// Demandes vers la console : du SA-1, de la conversion. Levées, permises.
    out_flag: [bool; 2],
    out_on: [bool; 2],
    pub irq: bool,
    /// Demandes vers le SA-1 : NMI, minuterie, copie, console.
    flag: [bool; 4],
    on: [bool; 4],
    clear: [bool; 4],
    level: [bool; 4],

    crv: u32,
    cnv: u32,
    civ: u32,
    snv: u32,
    siv: u32,
    timer: u8,
    hcnt: u32,
    vcnt: u32,
    banks: [u8; 4],
    sbm: u8,
    cbm: u8,
    swen: bool,
    cwen: bool,
    bwp: u8,
    siwp: u8,
    ciwp: u8,
    dcnt: u8,
    cdma: u8,
    dsa: u32,
    dda: u32,
    dtc: u32,
    two_bits: bool,
    brf: [u8; 16],
    math: u8,
    ma: u32,
    mb: u32,
    vbd: u8,
    va: u32,
    vbit: u32,
    hcr: u32,
    vcr: u32,
    result: u64,
    overflow: bool,
}
persist!(Regs { iram, h, v, lines, line, convert, pending, wake, vector, message, reset, ready, cmessage, ivsw, nvsw, out_flag, out_on, irq,
    flag, on, clear, level, crv, cnv, civ, snv, siv, timer, hcnt, vcnt, banks, sbm, cbm, swen, cwen, bwp, siwp, ciwp, dcnt, cdma, dsa, dda,
    dtc, two_bits, brf, math, ma, mb, vbd, va, vbit, hcr, vcr, result, overflow });

const NMI: usize = 0;
const TIMER: usize = 1;
const COPY: usize = 2;
const CALL: usize = 3;

pub struct Sa1 {
    cpu: Cpu,
    r: Regs,
    time: Budget,
}
persist!(Sa1 { cpu, r, time });

impl Sa1 {
    pub fn quick(&self) -> &[u8] { &self.r.iram }
}

struct View<'a, 'b> {
    r: &'a mut Regs,
    m: &'a mut Mem<'b>,
    left: &'a mut i64,
    /// Dernière adresse demandée par le processeur principal, qui a la priorité.
    mar: u32,
}

fn is_rom(a: u32) -> bool {
    a & 0x408000 == 0x008000 || a & 0xC00000 == 0xC00000
}
fn is_iram(a: u32) -> bool {
    matches!(a & 0x40F800, 0 | 0x3000)
}

impl Regs {
    /// Ce que la console voit dans les 4 Mio adressables, d'après les registres de banques.
    fn rom_at(&self, a: u32) -> usize {
        let low = a < 0x400000;
        let block = a >> 20 & 3;
        let b = self.banks[block as usize];
        let base = if low && b & 0x80 == 0 { block } else { b as u32 & 7 };
        (base << 20 | a & 0xFFFFF) as usize
    }
    fn protected(&self, a: u32) -> bool {
        !self.swen && !self.cwen && (a & 0x3FFFF) < 0x100 << self.bwp
    }
    fn raise(&mut self, i: usize) {
        self.flag[i] = true;
        if self.on[i] {
            self.clear[i] = false;
        }
    }
    fn raise_out(&mut self, i: usize) {
        self.out_flag[i] = true;
        self.irq |= self.out_on[i];
    }

    fn shared(&mut self, m: &mut Mem, r: u32, v: u8) -> bool {
        match r {
            0x2231 => {
                self.cdma = v;
                if v & 0x80 != 0 {
                    self.convert = false;
                }
            }
            0x2232..=0x2234 => set_byte(&mut self.dsa, r - 0x2232, v),
            0x2235..=0x2237 => {
                set_byte(&mut self.dda, r - 0x2235, v);
                let normal = self.dcnt & 0x20 == 0;
                if self.dcnt & 0x80 != 0 {
                    if normal && r == if self.dcnt & 4 == 0 { 0x2236 } else { 0x2237 } {
                        return true;
                    }
                    if !normal && self.dcnt & 0x10 != 0 && r == 0x2236 {
                        self.convert = true;
                        self.raise_out(1);
                    }
                }
            }
            _ => {}
        }
        _ = m;
        false
    }
    fn depth(&self) -> u32 {
        (self.cdma as u32 & 3).min(2)
    }

    /// Conversion à la volée : la console lit des tuiles, la mémoire contient des points.
    fn convert_read(&mut self, m: &mut Mem, a: u32) -> u8 {
        let depth = self.depth();
        let mask = (1 << (6 - depth)) - 1;
        if a & mask == 0 {
            let bpp = 2 << (2 - depth);
            let size = (self.cdma as u32 >> 2 & 7).min(5);
            let bpl = (8 << size) >> depth;
            let wrap = m.ram.len() as u32 - 1;
            let tile = (a.wrapping_sub(self.dsa) & wrap) >> (6 - depth);
            let (ty, tx) = (tile >> size, tile & ((1 << size) - 1));
            let mut at = self.dsa + ty * 8 * bpl + tx * bpp;
            for y in 0..8 {
                let mut bits = (0..bpp).fold(0u64, |d, k| d | (m.ram((at + k) as usize) as u64) << (k * 8));
                at += bpl;
                let mut out = [0u8; 8];
                for x in 0..8 {
                    for o in &mut out[..bpp as usize] {
                        *o |= ((bits & 1) as u8) << (7 - x);
                        bits >>= 1;
                    }
                }
                for k in 0..bpp {
                    self.iram[(self.dda + y * 2 + ((k & 6) << 3) + (k & 1)) as usize & 0x7FF] = out[k as usize];
                }
            }
        }
        self.iram[(self.dda + (a & mask)) as usize & 0x7FF]
    }
    fn convert_registers(&mut self) {
        let brf: [u8; 8] = self.brf[(self.line as usize & 1) * 8..][..8].try_into().unwrap();
        let bpp = 2 << (2 - self.depth());
        let at = (self.dda & 0x7FF & !((1 << (7 - self.depth())) - 1)) + (self.line & 8) * bpp + (self.line & 7) * 2;
        for k in 0..bpp {
            let v = (0..8).fold(0, |v, b| v | (brf[b] >> k & 1) << (7 - b));
            self.iram[(at + ((k & 6) << 3) + (k & 1)) as usize & 0x7FF] = v;
        }
        self.line = self.line + 1 & 15;
    }
}

impl View<'_, '_> {
    fn step(&mut self) {
        *self.left -= 2;
        let r = &mut *self.r;
        r.h += 2;
        if r.timer & 0x80 == 0 {
            if r.h >= 1364 {
                r.h = 0;
                r.v += 1;
                if r.v >= r.lines {
                    r.v = 0;
                }
            }
        } else {
            r.v = (r.v + (r.h >> 11)) & 0x1FF;
            r.h &= 0x7FF;
        }
        let hit = match r.timer & 3 {
            0 => false,
            1 => r.h == r.hcnt << 2,
            2 => r.v == r.vcnt && r.h == 0,
            _ => r.v == r.vcnt && r.h == r.hcnt << 2,
        };
        if hit {
            r.raise(TIMER);
        }
    }
    fn wait(&mut self, clash: bool, n: u32) {
        if clash {
            (0..n).for_each(|_| self.step());
        }
    }
    fn clash_ram(&self) -> bool {
        self.mar & 0x40E000 == 0x6000 || self.mar & 0xF00000 == 0x400000
    }
    fn clash_iram(&self) -> bool {
        self.mar & 0x40F800 == 0x3000
    }

    fn rom(&self, a: u32) -> u8 {
        let a = if a & 0x408000 == 0x8000 { (a & 0x800000) >> 2 | (a & 0x3F0000) >> 1 | a & 0x7FFF } else { a };
        self.m.rom(self.r.rom_at(a))
    }
    fn bitmap(&self, a: u32) -> (usize, u32, u8) {
        let a = a & 0xFFFFF;
        if self.r.two_bits { ((a >> 2) as usize, (a & 3) * 2, 3) } else { ((a >> 1) as usize, (a & 1) * 4, 15) }
    }
    /// Adresse dans la mémoire partagée, et si elle désigne un point.
    fn window(&self, a: u32) -> (u32, bool) {
        if a & 0x400000 != 0 {
            return (a, a & 0x200000 != 0);
        }
        let points = self.r.cbm & 0x80 != 0;
        let bank = self.r.cbm as u32 & if points { 0x7F } else { 0x1F };
        (bank * 0x2000 + (a & 0x1FFF), points)
    }
    fn vbr(&self, a: u32) -> u32 {
        let a = a & 0xFFFFFF;
        (if is_rom(a) {
            self.rom(a)
        } else if a & 0x40E000 == 0x6000 || a & 0xF00000 == 0x400000 {
            self.m.ram(a as usize)
        } else if is_iram(a) {
            self.r.iram[a as usize & 0x7FF]
        } else {
            0xFF
        }) as u32
    }

    fn copy(&mut self) {
        for _ in 0..self.r.dtc & 0xFFFF {
            let (from, to) = (self.r.dsa & 0xFFFFFF, self.r.dda & 0xFFFFFF);
            (self.r.dsa, self.r.dda) = (from + 1, to + 1);
            let (kind, ram) = (self.r.dcnt & 3, self.r.dcnt & 4 != 0);
            self.step();
            self.wait(kind != 0 || ram, 1);
            self.wait(self.clash_ram() && (kind == 1 || ram), 2);
            self.wait(self.clash_iram() && !ram, 1);
            let v = match kind {
                0 => self.rom(from),
                1 => self.m.ram(from as usize),
                2 => self.r.iram[from as usize & 0x7FF],
                _ => continue,
            };
            if ram { self.m.set(to as usize, v) } else { self.r.iram[to as usize & 0x7FF] = v }
        }
        self.r.dtc = 0xFFFF;
        self.r.raise(COPY);
    }

    fn get_io(&mut self, a: u32) -> u8 {
        let r = &mut *self.r;
        match 0x2200 | a & 0x1FF {
            0x2301 => r.message | (r.flag[NMI] as u8) << 4 | (r.flag[COPY] as u8) << 5 | (r.flag[TIMER] as u8) << 6 | (r.flag[CALL] as u8) << 7,
            0x2302 => {
                (r.hcr, r.vcr) = (r.h >> 2, r.v);
                byte(r.hcr, 0)
            }
            0x2303 => byte(r.hcr, 1),
            0x2304 => byte(r.vcr, 0),
            0x2305 => byte(r.vcr, 1),
            n @ 0x2306..=0x230A => (r.result >> ((n - 0x2306) * 8)) as u8,
            0x230B => (r.overflow as u8) << 7,
            n @ 0x230C..=0x230D => {
                let (va, bit) = (r.va, r.vbit);
                let v = (0..3).fold(0, |v, k| v | self.vbr(va + k) << (k * 8)) >> bit;
                if n == 0x230D && self.r.vbd & 0x80 != 0 {
                    self.advance();
                }
                byte(v, n - 0x230C)
            }
            _ => 0xFF,
        }
    }
    fn advance(&mut self) {
        let r = &mut *self.r;
        let n = r.vbd as u32 & 15;
        r.vbit += if n == 0 { 16 } else { n };
        r.va = r.va + (r.vbit >> 3) & 0xFFFFFF;
        r.vbit &= 7;
    }
    fn set_io(&mut self, a: u32, v: u8) {
        let r = &mut *self.r;
        match 0x2200 | a & 0x1FF {
            0x2209 => {
                r.cmessage = v & 15;
                (r.nvsw, r.ivsw) = (v & 0x10 != 0, v & 0x40 != 0);
                if v & 0x80 != 0 {
                    r.raise_out(0);
                }
            }
            0x220A => {
                for (i, b) in [(NMI, 4), (COPY, 5), (TIMER, 6), (CALL, 7)] {
                    let on = v >> b & 1 != 0;
                    if on && !r.on[i] && r.flag[i] {
                        r.clear[i] = false;
                    }
                    r.on[i] = on;
                }
            }
            0x220B => {
                for (i, b) in [(NMI, 4), (COPY, 5), (TIMER, 6), (CALL, 7)] {
                    r.clear[i] = v >> b & 1 != 0;
                    if r.clear[i] {
                        r.flag[i] = false;
                    }
                }
            }
            n @ 0x220C..=0x220D => set_byte(&mut r.snv, n & 1, v),
            n @ 0x220E..=0x220F => set_byte(&mut r.siv, n & 1, v),
            0x2210 => r.timer = v,
            0x2211 => (r.h, r.v) = (0, 0),
            n @ 0x2212..=0x2213 => set_byte(&mut r.hcnt, n & 1, v),
            n @ 0x2214..=0x2215 => set_byte(&mut r.vcnt, n & 1, v),
            0x2225 => r.cbm = v,
            0x2227 => r.cwen = v & 0x80 != 0,
            0x222A => r.ciwp = v,
            0x2230 => {
                r.dcnt = v;
                if v & 0x80 == 0 {
                    r.line = 0;
                }
            }
            n @ 0x2231..=0x2237 => {
                if self.r.shared(self.m, n, v) {
                    self.copy();
                }
            }
            n @ 0x2238..=0x2239 => set_byte(&mut r.dtc, n & 1, v),
            0x223F => r.two_bits = v & 0x80 != 0,
            n @ 0x2240..=0x224F => {
                r.brf[n as usize & 15] = v;
                if n & 7 == 7 && r.dcnt & 0xB0 == 0xA0 {
                    r.convert_registers();
                }
            }
            0x2250 => {
                r.math = v & 3;
                if v & 2 != 0 {
                    r.result = 0;
                }
            }
            n @ 0x2251..=0x2252 => set_byte(&mut r.ma, n - 0x2251, v),
            0x2253 => set_byte(&mut r.mb, 0, v),
            0x2254 => {
                set_byte(&mut r.mb, 1, v);
                let (a, b) = (r.ma as i16 as i32, r.mb as i16 as i32);
                match r.math {
                    0 => r.result = (a * b) as u32 as u64,
                    1 => {
                        let d = r.mb as i32;
                        r.result = if d == 0 { 0 } else {
                            let rest = a.rem_euclid(d);
                            ((rest as u32) << 16 | ((a - rest) / d) as u16 as u32) as u64
                        };
                        r.ma = 0;
                    }
                    _ => {
                        let sum = r.result.wrapping_add((a * b) as i64 as u64);
                        r.overflow = sum >> 40 & 1 != 0;
                        r.result = sum & 0xFF_FFFF_FFFF;
                    }
                }
                r.mb = 0;
            }
            0x2258 => {
                r.vbd = v;
                if v & 0x80 == 0 {
                    self.advance();
                }
            }
            n @ 0x2259..=0x225B => {
                set_byte(&mut r.va, n - 0x2259, v);
                if n == 0x225B {
                    r.vbit = 0;
                }
            }
            _ => {}
        }
    }
}

impl Bus for View<'_, '_> {
    fn read(&mut self, a: u32) -> u8 {
        self.step();
        if a & 0x40FE00 == 0x2200 {
            self.get_io(a)
        } else if is_rom(a) {
            self.wait(is_rom(self.mar), 1);
            self.rom(a)
        } else if a & 0x40E000 == 0x6000 || a & 0xE00000 == 0x400000 || a & 0xF00000 == 0x600000 {
            self.step();
            self.wait(self.clash_ram(), 2);
            let (a, points) = self.window(a);
            if points {
                let (at, shift, mask) = self.bitmap(a);
                self.m.ram(at) >> shift & mask
            } else {
                self.m.ram(a as usize)
            }
        } else if is_iram(a) {
            self.wait(self.clash_iram(), 2);
            self.r.iram[a as usize & 0x7FF]
        } else {
            0
        }
    }
    fn write(&mut self, a: u32, v: u8) {
        self.step();
        if a & 0x40FE00 == 0x2200 {
            self.set_io(a, v);
        } else if is_rom(a) {
            self.wait(is_rom(self.mar), 1);
        } else if a & 0x40E000 == 0x6000 || a & 0xE00000 == 0x400000 || a & 0xF00000 == 0x600000 {
            self.step();
            self.wait(self.clash_ram(), 2);
            let (a, points) = self.window(a);
            if points {
                let (at, shift, mask) = self.bitmap(a);
                let v = self.m.ram(at) & !(mask << shift) | (v & mask) << shift;
                self.m.set(at, v);
            } else if !self.r.protected(a) {
                self.m.set(a as usize, v);
            }
        } else if is_iram(a) {
            self.wait(self.clash_iram(), 2);
            if self.r.ciwp >> (a >> 8 & 7) & 1 != 0 {
                self.r.iram[a as usize & 0x7FF] = v;
            }
        }
    }
    fn idle(&mut self) {
        self.step();
    }
    fn last(&mut self, p: u8) {
        let r = &mut *self.r;
        r.wake = false;
        if r.level[NMI] && !r.clear[NMI] {
            r.clear[NMI] = true;
            r.flag[NMI] = true;
            (r.pending, r.wake, r.vector) = (true, true, r.cnv);
        } else if p & I == 0 {
            let asked = r.on[TIMER] && !r.clear[TIMER] || r.on[COPY] && !r.clear[COPY] || r.level[CALL] && !r.clear[CALL];
            if asked {
                (r.pending, r.wake, r.vector) = (true, true, r.civ);
            }
        }
    }
    fn pending(&self) -> bool {
        self.r.pending
    }
    fn woken(&mut self) -> bool {
        self.r.wake
    }
}

impl Sa1 {
    pub fn new(pal: bool) -> Self {
        Self {
            cpu: Cpu::default(),
            time: Budget::default(),
            r: Regs {
                iram: vec![0; 0x800], h: 0, v: 0, lines: if pal { 312 } else { 262 }, line: 0, convert: false, pending: false, wake: false,
                vector: 0, message: 0, reset: true, ready: false, cmessage: 0, ivsw: false, nvsw: false, out_flag: [false; 2],
                out_on: [false; 2], irq: false, flag: [false; 4], on: [false; 4], clear: [false; 4], level: [false; 4], crv: 0, cnv: 0,
                civ: 0, snv: 0, siv: 0, timer: 0, hcnt: 0, vcnt: 0, banks: [0, 1, 2, 3], sbm: 0, cbm: 0, swen: false, cwen: false, bwp: 15,
                siwp: 0, ciwp: 0, dcnt: 0, cdma: 0, dsa: 0, dda: 0, dtc: 0, two_bits: false, brf: [0; 16], math: 0, ma: 0, mb: 0, vbd: 0,
                va: 0, vbit: 0, hcr: 0, vcr: 0, result: 0, overflow: false,
            },
        }
    }
    pub fn irq(&self) -> bool {
        self.r.irq
    }

    pub fn run(&mut self, m: &mut Mem, mar: u32, clocks: u32, ratio: u32) {
        self.time.add(clocks, ratio);
        let mut b = View { r: &mut self.r, m, left: &mut self.time.left, mar };
        while *b.left > 0 {
            if b.r.reset || b.r.ready {
                b.step();
            } else if std::mem::take(&mut b.r.pending) {
                let vector = b.r.vector as u16;
                self.cpu.interrupt_at(&mut b, vector);
            } else {
                self.cpu.step(&mut b);
            }
        }
    }

    /// Les pages de ROM, telles que la console les voit.
    pub fn rom_page(&self, bank: u32, high: bool) -> Option<usize> {
        if bank >= 0xC0 {
            return Some(self.r.rom_at((bank & 0x3F | 0x40) << 16 | (high as u32) << 15));
        }
        (bank & 0x40 == 0 && high).then(|| self.r.rom_at((bank & 0x80) << 14 | (bank & 0x3F) << 15))
    }
    /// Vecteurs d'interruption détournés.
    pub fn vector(&self, a: u32) -> Option<u8> {
        match a & 0x40FFFE {
            0xFFEA if self.r.nvsw => Some(byte(self.r.snv, a & 1)),
            0xFFEE if self.r.ivsw => Some(byte(self.r.siv, a & 1)),
            _ => None,
        }
    }

    fn shared_at(&self, a: u32) -> u32 {
        if a & 0x400000 == 0 { self.r.sbm as u32 * 0x2000 + (a & 0x1FFF) } else { a }
    }
    pub fn ram_read(&mut self, m: &mut Mem, a: u32) -> u8 {
        let a = self.shared_at(a) & 0xFFFFF;
        if self.r.convert { self.r.convert_read(m, a) } else { m.ram(a as usize) }
    }
    pub fn ram_write(&mut self, m: &mut Mem, a: u32, v: u8) {
        let a = self.shared_at(a);
        if !self.r.protected(a) {
            m.set(a as usize, v);
        }
    }
    /// Case de la petite mémoire de la puce, pour un code de triche.
    pub fn cell(&mut self, a: u32) -> &mut u8 {
        &mut self.r.iram[a as usize & 0x7FF]
    }
    pub fn read(&mut self, a: u32, open: u8) -> u8 {
        let r = &self.r;
        match a & 0xFFFF {
            0x2300 => r.cmessage | (r.nvsw as u8) << 4 | (r.out_flag[1] as u8) << 5 | (r.ivsw as u8) << 6 | (r.out_flag[0] as u8) << 7,
            0x3000..=0x37FF => r.iram[a as usize & 0x7FF],
            _ => open,
        }
    }
    /// Renvoie vrai si les banques de ROM ont changé.
    pub fn write(&mut self, m: &mut Mem, a: u32, v: u8) -> bool {
        let r = &mut self.r;
        match a & 0xFFFF {
            0x3000..=0x37FF => {
                if r.siwp >> (a >> 8 & 7) & 1 != 0 {
                    r.iram[a as usize & 0x7FF] = v;
                }
            }
            0x2200 => {
                if r.reset && v & 0x20 == 0 {
                    self.cpu = Cpu { pc: r.crv as u16, ..Cpu::default() };
                    r.ciwp = 0;
                    r.pending = false;
                }
                r.message = v & 15;
                (r.level[NMI], r.reset, r.ready, r.level[CALL]) = (v & 0x10 != 0, v & 0x20 != 0, v & 0x40 != 0, v & 0x80 != 0);
                for i in [NMI, CALL] {
                    if r.level[i] {
                        r.raise(i);
                    }
                }
            }
            0x2201 => {
                for (i, b) in [(0, 7), (1, 5)] {
                    let on = v >> b & 1 != 0;
                    r.irq |= on && !r.out_on[i] && r.out_flag[i];
                    r.out_on[i] = on;
                }
            }
            0x2202 => {
                r.out_flag[0] &= v & 0x80 == 0;
                r.out_flag[1] &= v & 0x20 == 0;
                if r.out_flag == [false; 2] {
                    r.irq = false;
                }
            }
            n @ 0x2203..=0x2204 => set_byte(&mut r.crv, n - 0x2203, v),
            n @ 0x2205..=0x2206 => set_byte(&mut r.cnv, n - 0x2205, v),
            n @ 0x2207..=0x2208 => set_byte(&mut r.civ, n - 0x2207, v),
            n @ 0x2220..=0x2223 => {
                r.banks[n as usize & 3] = v & 0x87;
                return true;
            }
            0x2224 => r.sbm = v & 31,
            0x2226 => r.swen = v & 0x80 != 0,
            0x2228 => r.bwp = v & 15,
            0x2229 => r.siwp = v,
            n @ 0x2231..=0x2237 => {
                if r.shared(m, n, v) {
                    View { r, m, left: &mut self.time.left, mar: 0 }.copy();
                }
            }
            _ => {}
        }
        false
    }
}
