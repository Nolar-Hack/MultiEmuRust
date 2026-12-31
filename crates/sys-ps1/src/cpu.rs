//! Processeur R3000A : entiers, exceptions, et coprocesseur de géométrie à côté.

use crate::{gte::Gte, hw::Hw};
use emu_core::persist;

/// Causes d'exception.
const INT: u32 = 0;
const LOAD: u32 = 4;
const STORE: u32 = 5;
const SYSCALL: u32 = 8;
const BREAK: u32 = 9;
const ILLEGAL: u32 = 10;
const NO_COP: u32 = 11;
const OVERFLOW: u32 = 12;

pub struct Cpu {
    pub r: [u32; 32],
    pub pc: u32,
    pub next: u32,
    /// Instruction en cours, et si elle suit un saut.
    at: u32,
    slot: bool,
    pub jumped: bool,
    pub hi: u32,
    pub lo: u32,
    /// Une lecture n'arrive dans le registre qu'après l'instruction suivante.
    pub load: [u32; 2],
    wrote: u32,
    pub sr: u32,
    cause: u32,
    epc: u32,
    badv: u32,
    target: u32,
    debug: [u32; 5],
    pub gte: Gte,
    /// Fin du calcul en cours des multiplications et du coprocesseur.
    pub math: u64,
    geo: u64,
    /// Étiquettes du cache d'instructions, et ligne où l'on se trouve.
    pub tags: [u32; 256],
    line: u32,
    /// Le cache vient d'être vidé : le programme a peut-être changé.
    pub flushed: bool,
}
persist!(Cpu { r, pc, next, at, slot, jumped, hi, lo, load, wrote, sr, cause, epc, badv, target, debug, gte, math, geo, tags, line });

impl Default for Cpu {
    fn default() -> Self {
        Self {
            r: [0; 32], pc: 0xBFC0_0000, next: 0xBFC0_0004, at: 0, slot: false, jumped: false, hi: 0, lo: 0, load: [0; 2], wrote: 0,
            sr: 0x0040_0000, cause: 0, epc: 0, badv: 0, target: 0, debug: [0; 5], gte: Gte::default(), math: 0, geo: 0, tags: [1; 256], line: 1, flushed: false,
        }
    }
}

impl Cpu {
    pub fn jump(&mut self, pc: u32) {
        (self.pc, self.next, self.slot, self.jumped, self.line) = (pc, pc.wrapping_add(4), false, false, 1);
    }

    /// Rien de particulier en cours : ni saut, ni lecture qui arrive, ni interruption, ni cache isolé.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    #[inline(always)]
    pub fn ordinary(&self, irq: bool) -> bool {
        !self.jumped && self.load[0] == 0 && self.pc & 3 == 0 && crate::jit::covers(self.pc) && self.sr >> 16 & 1 == 0 && !(irq && self.sr & 0x401 == 0x401)
    }
    /// Reprend après le code traduit, qui ne tient à jour que l'adresse.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pub fn resume(&mut self) {
        if !self.jumped { self.next = self.pc.wrapping_add(4) }
        self.line = 1;
    }
    /// Un ordre au coprocesseur de géométrie, venu du code traduit. Rend la valeur lue.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pub fn geometry(&mut self, h: &mut Hw, i: u32) -> u32 {
        let (rs, rt, rd) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31);
        if i >> 26 == 18 {
            // La lecture en attente est au code traduit.
            let wait = self.load;
            self.cop2(h, i, rs, rt, rd, self.r[rt as usize], 0);
            return std::mem::replace(&mut self.load, wait)[1];
        }
        let a = self.r[rs as usize].wrapping_add(i as i16 as i32 as u32);
        self.wait_geo(h);
        if i >> 26 == 50 { let v = h.read32(a); self.gte.write(rt, v) } else { h.write32(a, self.gte.read(rt)) }
        0
    }

    fn raise(&mut self, code: u32, cop: u32) {
        let base = if self.sr >> 22 & 1 != 0 { 0xBFC0_0180 } else { 0x8000_0080 };
        self.sr = self.sr & !0x3F | self.sr << 2 & 0x3F;
        self.cause = self.cause & 0xFF00 | code << 2 | cop << 28 | (self.slot as u32) << 31;
        self.epc = if self.slot { self.at.wrapping_sub(4) } else { self.at };
        if self.slot { self.target = if code == INT { self.next } else { self.pc } }
        (self.pc, self.next, self.jumped) = (base, base + 4, false);
        self.wrote = 0;
    }

    #[inline(always)]
    fn set(&mut self, r: u32, v: u32) {
        self.r[r as usize & 31] = v;
        self.wrote = r;
    }

    #[inline(always)]
    fn fetch(&mut self, h: &mut Hw) -> u32 {
        let a = self.pc;
        if a >> 4 != self.line {
            self.line = a >> 4;
            if a >> 29 != 5 {
                // Une ligne absente du cache se lit d'un trait.
                let i = (a >> 4 & 0xFF) as usize;
                let tag = a & 0x1FFF_FFF0;
                if self.tags[i] != tag {
                    self.tags[i] = tag;
                    let words = 4 - (a >> 2 & 3) as u64;
                    h.now += if a & 0x1FFF_FFFF < 0x80_0000 { 3 + words } else { 24 * words };
                }
            }
        }
        if a >> 29 == 5 { h.now += if a & 0x1FFF_FFFF < 0x80_0000 { 4 } else { 23 } }
        h.code(a)
    }

    /// Une instruction.
    #[inline(always)]
    pub fn step(&mut self, h: &mut Hw) {
        self.at = self.pc;
        self.slot = self.jumped;
        self.jumped = false;
        if self.pc & 3 != 0 {
            self.badv = self.pc;
            return self.raise(LOAD, 0);
        }
        let i = self.fetch(h);
        h.now += 1;
        // Le coprocesseur termine son ordre avant qu'une interruption soit servie.
        if h.irq && self.sr & 0x401 == 0x401 && i >> 25 != 0x25 {
            let [r, v] = std::mem::take(&mut self.load);
            self.r[r as usize & 31] = v;
            self.r[0] = 0;
            return self.raise(INT, 0);
        }
        self.pc = self.next;
        self.next = self.next.wrapping_add(4);
        let [lr, lv] = self.load;
        self.load = [0; 2];
        self.wrote = 0;
        self.run(h, i, lr, lv);
        if self.wrote != lr { self.r[lr as usize & 31] = lv }
        self.r[0] = 0;
    }

    #[inline(always)]
    fn branch(&mut self, i: u32, yes: bool) {
        self.jumped = true;
        if yes { self.next = self.pc.wrapping_add((i as i16 as i32 as u32) << 2) }
    }
    #[inline(always)]
    fn later(&mut self, r: u32, v: u32, lr: u32) {
        self.load = [r, v];
        // Deux lectures de suite vers le même registre : la première est perdue.
        if r == lr { self.wrote = r }
    }
    #[cold]
    fn bad(&mut self, a: u32, code: u32) {
        self.badv = a;
        self.raise(code, 0);
    }

    #[inline(always)]
    fn run(&mut self, h: &mut Hw, i: u32, lr: u32, lv: u32) {
        let (rs, rt, rd) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31);
        let (s, t) = (self.r[rs as usize], self.r[rt as usize]);
        let imm = i as i16 as i32 as u32;
        let a = s.wrapping_add(imm);
        match i >> 26 {
            0 => self.special(h, i, s, t, rd),
            1 => {
                // Le lien s'écrit même si le saut n'a pas lieu.
                let yes = ((s as i32) < 0) != (rt & 1 != 0);
                if rt & 0x1E == 0x10 { self.set(31, self.next) }
                self.branch(i, yes);
            }
            2 => { self.jumped = true; self.next = self.pc & 0xF000_0000 | (i & 0x3FF_FFFF) << 2 }
            3 => { self.set(31, self.next); self.jumped = true; self.next = self.pc & 0xF000_0000 | (i & 0x3FF_FFFF) << 2 }
            4 => self.branch(i, s == t),
            5 => self.branch(i, s != t),
            6 => self.branch(i, s as i32 <= 0),
            7 => self.branch(i, s as i32 > 0),
            8 => match (s as i32).checked_add(imm as i32) { Some(v) => self.set(rt, v as u32), None => self.raise(OVERFLOW, 0) },
            9 => self.set(rt, a),
            10 => self.set(rt, ((s as i32) < imm as i32) as u32),
            11 => self.set(rt, (s < imm) as u32),
            12 => self.set(rt, s & i & 0xFFFF),
            13 => self.set(rt, s | i & 0xFFFF),
            14 => self.set(rt, s ^ i & 0xFFFF),
            15 => self.set(rt, i << 16),
            16 => self.cop0(h.irq, i, rs, rt, rd, t, lr),
            18 => self.cop2(h, i, rs, rt, rd, t, lr),
            17 | 19 => self.raise(NO_COP, i >> 26 & 3),
            32 => { let v = h.read8(a) as i8 as i32 as u32; self.later(rt, v, lr) }
            33 => if a & 1 != 0 { self.bad(a, LOAD) } else { let v = h.read16(a) as i16 as i32 as u32; self.later(rt, v, lr) },
            34 | 38 => {
                // La moitié d'un mot mal aligné s'ajoute à ce que l'autre vient de lire.
                let old = if lr == rt { lv } else { t };
                let w = h.read32(a & !3);
                let k = (a & 3) * 8;
                let v = if i >> 26 == 34 { old & (0x00FF_FFFFu32 >> k) | w << (24 - k) } else { old & !(0xFFFF_FFFFu32 >> k) | w >> k };
                self.later(rt, v, lr);
            }
            35 => if a & 3 != 0 { self.bad(a, LOAD) } else { let v = h.read32(a); self.later(rt, v, lr) },
            36 => { let v = h.read8(a) as u32; self.later(rt, v, lr) }
            37 => if a & 1 != 0 { self.bad(a, LOAD) } else { let v = h.read16(a) as u32; self.later(rt, v, lr) },
            40 => self.store(h, a, |h| h.write8(a, t)),
            41 => if a & 1 != 0 { self.bad(a, STORE) } else { self.store(h, a, |h| h.write16(a, t)) },
            42 | 46 => {
                let (b, k) = (a & !3, (a & 3) * 8);
                self.store(h, a, |h| {
                    let w = h.peek32(b);
                    h.write32(b, if i >> 26 == 42 { w & !(0xFFFF_FFFFu32 >> (24 - k)) | t >> (24 - k) } else { w & !(0xFFFF_FFFFu32 << k) | t << k });
                });
            }
            43 => if a & 3 != 0 { self.bad(a, STORE) } else { self.store(h, a, |h| h.write32(a, t)) },
            50 => if a & 3 != 0 { self.bad(a, LOAD) } else {
                self.wait_geo(h);
                let v = h.read32(a);
                self.gte.write(rt, v);
            },
            58 => if a & 3 != 0 { self.bad(a, STORE) } else {
                self.wait_geo(h);
                let v = self.gte.read(rt);
                self.store(h, a, |h| h.write32(a, v));
            },
            48 | 49 | 51 | 56 | 57 | 59 => self.raise(NO_COP, i >> 26 & 3),
            _ => self.raise(ILLEGAL, 0),
        }
    }

    #[inline(always)]
    fn store(&mut self, h: &mut Hw, a: u32, f: impl FnOnce(&mut Hw)) {
        if self.sr >> 16 & 1 == 0 {
            f(h);
        } else {
            // Cache isolé : le bios s'en sert pour le vider.
            self.tags[(a >> 4 & 0xFF) as usize] = 1;
            self.line = 1;
            self.flushed = true;
        }
    }

    #[inline(always)]
    fn special(&mut self, h: &mut Hw, i: u32, s: u32, t: u32, rd: u32) {
        let sh = i >> 6 & 31;
        match i & 63 {
            0 => self.set(rd, t << sh),
            2 => self.set(rd, t >> sh),
            3 => self.set(rd, (t as i32 >> sh) as u32),
            4 => self.set(rd, t << (s & 31)),
            6 => self.set(rd, t >> (s & 31)),
            7 => self.set(rd, (t as i32 >> (s & 31)) as u32),
            8 => { self.jumped = true; self.next = s }
            9 => { self.set(rd, self.next); self.jumped = true; self.next = s }
            12 => self.raise(SYSCALL, 0),
            13 => self.raise(BREAK, 0),
            16 => { h.now = h.now.max(self.math); self.set(rd, self.hi) }
            17 => self.hi = s,
            18 => { h.now = h.now.max(self.math); self.set(rd, self.lo) }
            19 => self.lo = s,
            24 | 25 => {
                let v = if i & 1 == 0 { (s as i32 as i64 * t as i32 as i64) as u64 } else { s as u64 * t as u64 };
                (self.hi, self.lo) = ((v >> 32) as u32, v as u32);
                let size = if i & 1 == 0 { (s ^ (s as i32 >> 31) as u32).leading_zeros() } else { s.leading_zeros() };
                self.math = h.now + if size > 20 { 6 } else if size > 11 { 9 } else { 13 };
            }
            26 => {
                (self.lo, self.hi) = match (s as i32, t as i32) {
                    (n, 0) => (if n >= 0 { !0 } else { 1 }, s),
                    (i32::MIN, -1) => (0x8000_0000, 0),
                    (n, d) => ((n / d) as u32, (n % d) as u32),
                };
                self.math = h.now + 36;
            }
            27 => {
                (self.lo, self.hi) = if t == 0 { (!0, s) } else { (s / t, s % t) };
                self.math = h.now + 36;
            }
            32 => match (s as i32).checked_add(t as i32) { Some(v) => self.set(rd, v as u32), None => self.raise(OVERFLOW, 0) },
            33 => self.set(rd, s.wrapping_add(t)),
            34 => match (s as i32).checked_sub(t as i32) { Some(v) => self.set(rd, v as u32), None => self.raise(OVERFLOW, 0) },
            35 => self.set(rd, s.wrapping_sub(t)),
            36 => self.set(rd, s & t),
            37 => self.set(rd, s | t),
            38 => self.set(rd, s ^ t),
            39 => self.set(rd, !(s | t)),
            42 => self.set(rd, ((s as i32) < t as i32) as u32),
            43 => self.set(rd, (s < t) as u32),
            _ => self.raise(ILLEGAL, 0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cop0(&mut self, irq: bool, i: u32, rs: u32, rt: u32, rd: u32, t: u32, lr: u32) {
        match rs {
            0 => {
                let v = match rd {
                    3 => self.debug[0], 5 => self.debug[1], 7 => self.debug[2], 9 => self.debug[3], 11 => self.debug[4],
                    6 => self.target, 8 => self.badv, 12 => self.sr, 13 => self.cause & !0x400 | (irq as u32) << 10, 14 => self.epc, 15 => 2,
                    _ => 0,
                };
                self.later(rt, v, lr);
            }
            4 => match rd {
                3 => self.debug[0] = t, 5 => self.debug[1] = t, 7 => self.debug[2] = t, 9 => self.debug[3] = t, 11 => self.debug[4] = t,
                12 => self.sr = t & 0xF27F_FF3F,
                13 => self.cause = self.cause & !0x300 | t & 0x300,
                _ => {}
            },
            16.. if i & 63 == 16 => self.sr = self.sr & !15 | self.sr >> 2 & 15,
            _ => {}
        }
    }

    #[inline(always)]
    fn wait_geo(&mut self, h: &mut Hw) {
        h.now = h.now.max(self.geo);
    }
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn cop2(&mut self, h: &mut Hw, i: u32, rs: u32, rt: u32, rd: u32, t: u32, lr: u32) {
        if self.sr >> 30 & 1 == 0 { return self.raise(NO_COP, 2) }
        self.wait_geo(h);
        match rs {
            0 => { let v = self.gte.read(rd); self.later(rt, v, lr) }
            2 => { let v = self.gte.read(rd + 32); self.later(rt, v, lr) }
            4 => self.gte.write(rd, t),
            6 => self.gte.write(rd + 32, t),
            16.. => {
                self.geo = h.now + self.gte.run(i);
                for k in 0..std::mem::take(&mut self.gte.count) { let (at, p) = self.gte.points[k]; h.gpu.exact.add(at, p) }
            }
            _ => {}
        }
    }
}
