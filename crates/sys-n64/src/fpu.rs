//! Calculs à virgule du processeur principal.

use crate::cpu::{Cpu, FPE, STATUS};
use crate::hw::Hw;

impl Cpu {
    /// Sans ce bit, les registres vont par paires : l'impair est la moitié haute du pair.
    #[inline(always)]
    fn wide(&self) -> bool { self.c[STATUS] >> 26 & 1 != 0 }
    #[inline(always)]
    pub fn f32(&self, r: usize) -> u32 {
        if self.wide() || r & 1 == 0 { self.f[r] as u32 } else { (self.f[r - 1] >> 32) as u32 }
    }
    #[inline(always)]
    pub fn fset32(&mut self, r: usize, v: u32) {
        if self.wide() || r & 1 == 0 { self.f[r] = self.f[r] & !0xFFFF_FFFF | v as u64 } else { self.f[r - 1] = self.f[r - 1] & 0xFFFF_FFFF | (v as u64) << 32 }
    }
    #[inline(always)]
    pub fn f64(&self, r: usize) -> u64 { self.f[if self.wide() { r } else { r & !1 }] }
    #[inline(always)]
    pub fn fset64(&mut self, r: usize, v: u64) { let r = if self.wide() { r } else { r & !1 }; self.f[r] = v }

    /// Arrondit comme demandé : au plus proche, vers zéro, vers le haut, vers le bas.
    fn round(mode: u32, v: f64) -> f64 {
        match mode & 3 { 0 => v.round_ties_even(), 1 => v.trunc(), 2 => v.ceil(), _ => v.floor() }
    }
    fn to_word(v: f64) -> u32 { if v.is_nan() || !(-2147483648.0..2147483648.0).contains(&v) { 0x7FFF_FFFF } else { v as i32 as u32 } }
    fn to_long(v: f64) -> u64 { if v.is_nan() || !(-9.3e18..9.3e18).contains(&v) { 0x7FFF_FFFF_FFFF_FFFF } else { v as i64 as u64 } }

    fn test(&mut self, cond: u32, a: f64, b: f64) {
        let odd = a.is_nan() || b.is_nan();
        let yes = cond & 1 != 0 && odd || cond & 2 != 0 && a == b || cond & 4 != 0 && a < b;
        self.fcr31 = self.fcr31 & !(1 << 23) | (yes as u32) << 23;
    }

    #[inline(always)]
    pub fn cop1(&mut self, h: &mut Hw, i: u32) {
        let (rt, fs, fd) = ((i >> 16 & 31) as usize, (i >> 11 & 31) as usize, (i >> 6 & 31) as usize);
        match i >> 21 & 31 {
            0 => { let v = self.f32(fs); self.put(rt, v as i32 as i64 as u64) }
            1 => { let v = self.f64(fs); self.put(rt, v) }
            2 => { let v = match fs { 0 => 0xA00, 31 => self.fcr31, _ => 0 }; self.put(rt, v as i32 as i64 as u64) }
            4 => { let v = self.r[rt] as u32; self.fset32(fs, v) }
            5 => { let v = self.r[rt]; self.fset64(fs, v) }
            6 => if fs == 31 {
                self.fcr31 = self.r[rt] as u32 & 0x0183_FFFF;
                if self.fcr31 >> 12 & (self.fcr31 >> 7 | 0x20) & 0x3F != 0 { self.raise(FPE) }
            },
            8 => {
                let yes = (self.fcr31 >> 23 & 1 != 0) == (rt & 1 != 0);
                if rt & 2 != 0 { self.likely(h, i, yes) } else { self.branch(h, i, yes) }
            }
            16 => self.single(h, i & 63, rt, fs, fd),
            17 => self.double(h, i & 63, rt, fs, fd),
            20 => self.from_int(i & 63, self.f32(fs) as i32 as i64, fd),
            21 => self.from_int(i & 63, self.f64(fs) as i64, fd),
            _ => {}
        }
    }
    #[inline(always)]
    fn put(&mut self, r: usize, v: u64) { if r != 0 { self.r[r] = v } }

    #[inline(always)]
    fn single(&mut self, h: &mut Hw, op: u32, rt: usize, fs: usize, fd: usize) {
        let a = f32::from_bits(self.f32(fs));
        let b = || f32::from_bits(self.f32(rt));
        let v = match op {
            0 => { h.now += 2; a + b() }
            1 => { h.now += 2; a - b() }
            2 => { h.now += 4; a * b() }
            3 => { h.now += 28; a / b() }
            4 => { h.now += 28; a.sqrt() }
            5 => return self.fset32(fd, a.to_bits() & 0x7FFF_FFFF),
            6 => return { let v = self.f64(fs); self.fset64(fd, v) },
            7 => return self.fset32(fd, a.to_bits() ^ 0x8000_0000),
            8..=11 => return self.fset64(fd, Self::to_long(Self::round(op, a as f64))),
            12..=15 => return self.fset32(fd, Self::to_word(Self::round(op, a as f64))),
            33 => return self.fset64(fd, (a as f64).to_bits()),
            36 => return self.fset32(fd, Self::to_word(Self::round(self.fcr31, a as f64))),
            37 => return self.fset64(fd, Self::to_long(Self::round(self.fcr31, a as f64))),
            48.. => { let b = b() as f64; return self.test(op, a as f64, b) }
            _ => return,
        };
        self.fset32(fd, v.to_bits());
    }
    #[inline(always)]
    fn double(&mut self, h: &mut Hw, op: u32, rt: usize, fs: usize, fd: usize) {
        let a = f64::from_bits(self.f64(fs));
        let b = || f64::from_bits(self.f64(rt));
        let v = match op {
            0 => { h.now += 2; a + b() }
            1 => { h.now += 2; a - b() }
            2 => { h.now += 7; a * b() }
            3 => { h.now += 57; a / b() }
            4 => { h.now += 57; a.sqrt() }
            5 => return self.fset64(fd, a.to_bits() & !(1 << 63)),
            6 => a,
            7 => return self.fset64(fd, a.to_bits() ^ 1 << 63),
            8..=11 => return self.fset64(fd, Self::to_long(Self::round(op, a))),
            12..=15 => return self.fset32(fd, Self::to_word(Self::round(op, a))),
            32 => return self.fset32(fd, (a as f32).to_bits()),
            36 => return self.fset32(fd, Self::to_word(Self::round(self.fcr31, a))),
            37 => return self.fset64(fd, Self::to_long(Self::round(self.fcr31, a))),
            48.. => { let b = b(); return self.test(op, a, b) }
            _ => return,
        };
        self.fset64(fd, v.to_bits());
    }
    fn from_int(&mut self, op: u32, v: i64, fd: usize) {
        match op {
            32 => self.fset32(fd, (v as f32).to_bits()),
            33 => self.fset64(fd, (v as f64).to_bits()),
            _ => {}
        }
    }
}
