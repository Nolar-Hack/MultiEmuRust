//! Processeur principal, un VR4300 : 64 bits, avec sa table de pages et ses exceptions.

use crate::hw::Hw;
use emu_core::persist;

pub const INT: u32 = 0;
const MOD: u32 = 1;
const TLBL: u32 = 2;
const TLBS: u32 = 3;
const ADEL: u32 = 4;
const ADES: u32 = 5;
const SYSCALL: u32 = 8;
const BREAK: u32 = 9;
const RESERVED: u32 = 10;
const COP: u32 = 11;
const OVERFLOW: u32 = 12;
const TRAP: u32 = 13;
pub const FPE: u32 = 15;

pub const STATUS: usize = 12;
pub const CAUSE: usize = 13;
const EPC: usize = 14;

/// Cycles comptés par instruction : une moyenne, attentes de la mémoire comprises.
pub const PACE: u64 = 2;

pub struct Cpu {
    pub r: [u64; 32],
    pub hi: u64,
    pub lo: u64,
    pub pc: u32,
    pub next: u32,
    /// L'instruction en cours suit un saut ; et la prochaine en suivra un.
    slot: bool,
    jumped: bool,
    /// Adresse de l'instruction en cours.
    at: u32,
    pub c: [u64; 32],
    /// Pages : masque, haut, bas pair, bas impair.
    pub tlb: [[u64; 4]; 32],
    linked: bool,
    pub f: [u64; 32],
    pub fcr31: u32,
    /// Page de code en cours : numéro, et adresse en mémoire.
    page: u32,
    base: u32,
}
persist!(Cpu { r, hi, lo, pc, next, slot, jumped, at, c, tlb, linked, f, fcr31, page, base });

#[inline(always)]
fn sx(v: u32) -> u64 { v as i32 as i64 as u64 }

type Read<T> = Option<T>;

/// Une adresse où la puce de dessin peint peut-être encore.
#[inline(always)]
fn guard(h: &mut Hw, pa: u32) { if pa.wrapping_sub(h.guard.0) < h.guard.1 { h.settle(pa, pa + 8) } }

impl Cpu {
    /// État laissé par la console quand elle rend la main au jeu.
    pub fn new(seed: u32, pal: bool) -> Self {
        let mut c = [0; 32];
        (c[1], c[STATUS], c[15], c[16], c[9]) = (31, 0x3400_0000, 0xB22, 0x7006_E463, 0x5000);
        (c[EPC], c[30], c[8], c[4]) = (!0, !0, !0, 0x7F_FFF0);
        let mut r = [0; 32];
        r[11] = sx(0xA400_0040);
        r[20] = !pal as u64;
        r[22] = seed as u64;
        r[29] = sx(0xA400_1FF0);
        r[31] = sx(if pal { 0xA400_1554 } else { 0xA400_1550 });
        Self {
            r, hi: 0, lo: 0, pc: 0xA400_0040, next: 0xA400_0044, slot: false, jumped: false, at: 0, c, tlb: [[0, 0x8000_0000, 0, 0]; 32], linked: false,
            f: [0; 32], fcr31: 0, page: !0, base: 0,
        }
    }

    // --- Exceptions ---

    fn enter(&mut self, code: u32, unit: u32, vector: u32) {
        let exl = self.c[STATUS] & 2 != 0;
        self.c[CAUSE] = self.c[CAUSE] & 0xFF00 | (code << 2) as u64 | (unit as u64) << 28;
        if !exl {
            self.c[EPC] = sx(if self.slot { self.at.wrapping_sub(4) } else { self.at });
            if self.slot { self.c[CAUSE] |= 1 << 31 }
            self.c[STATUS] |= 2;
        }
        let base = if self.c[STATUS] >> 22 & 1 != 0 { 0xBFC0_0200 } else { 0x8000_0000 };
        self.pc = base + if exl { 0x180 } else { vector };
        self.next = self.pc.wrapping_add(4);
        (self.slot, self.jumped) = (false, false);
    }
    #[cold]
    pub fn raise(&mut self, code: u32) { self.enter(code, 0, 0x180) }
    #[cold]
    fn unusable(&mut self, unit: u32) { self.enter(COP, unit, 0x180) }
    #[cold]
    fn bad_address(&mut self, va: u32, code: u32) {
        self.note(va);
        self.raise(code);
    }
    fn note(&mut self, va: u32) {
        self.c[8] = sx(va);
        self.c[4] = self.c[4] & !0x7F_FFFF | (va as u64 >> 13) << 4 & 0x7F_FFF0;
        self.c[20] = self.c[20] & !0xFFFF_FFFF | (va as u64 >> 13) << 4 & 0x7F_FFF0 | (sx(va) >> 62) << 31;
    }
    #[cold]
    fn miss(&mut self, va: u32, code: u32, refill: bool) {
        self.note(va);
        self.c[10] = self.c[10] & 0xFF | sx(va & !0x1FFF);
        self.enter(code, 0, if refill { 0 } else { 0x180 });
    }
    /// Une interruption attend-elle, et le jeu l'accepte-t-il ?
    #[inline]
    pub fn check(&mut self, h: &Hw) {
        self.c[CAUSE] = self.c[CAUSE] & !0x400 | if h.mi_irq & h.mi_mask != 0 { 0x400 } else { 0 };
        if self.c[CAUSE] & self.c[STATUS] & 0xFF00 != 0 && self.c[STATUS] & 7 == 1 {
            (self.at, self.slot) = (self.pc, self.jumped);
            // Après un saut, on reviendra au saut lui-même.
            self.enter(INT, 0, 0x180);
        }
    }

    // --- Adresses ---

    fn look_up(&self, va: u32) -> Option<(u32, bool, bool)> {
        let asid = self.c[10] & 0xFF;
        for e in &self.tlb {
            let mask = (e[0] as u32 & 0x1FF_E000) | 0x1FFF;
            if (va ^ e[1] as u32) & !mask != 0 || e[2] & e[3] & 1 == 0 && e[1] & 0xFF != asid { continue }
            let half = (mask + 1) >> 1;
            let lo = e[2 + (va & half != 0) as usize];
            let pa = ((lo >> 6) as u32) << 12 & !(half - 1) | va & (half - 1);
            return Some((pa, lo & 2 != 0, lo & 4 != 0));
        }
        None
    }
    #[inline(always)]
    fn place(&mut self, va: u32, write: bool) -> Read<u32> {
        if va >> 30 == 2 { return Some(va & 0x1FFF_FFFF) }
        self.mapped(va, write)
    }
    fn mapped(&mut self, va: u32, write: bool) -> Read<u32> {
        let code = if write { TLBS } else { TLBL };
        match self.look_up(va) {
            None => { self.miss(va, code, true); None }
            Some((_, false, _)) => { self.miss(va, code, false); None }
            Some((_, _, false)) if write => { self.miss(va, MOD, false); None }
            Some((pa, ..)) => Some(pa),
        }
    }

    #[inline(always)]
    fn r8(&mut self, h: &mut Hw, va: u32) -> Read<u8> {
        let pa = self.place(va, false)?;
        Some(if pa < 0x80_0000 { guard(h, pa); h.ram.r8(pa) } else { (h.read(pa & !3) >> ((3 - (pa & 3)) * 8)) as u8 })
    }
    #[inline(always)]
    fn r16(&mut self, h: &mut Hw, va: u32) -> Read<u16> {
        if va & 1 != 0 { self.bad_address(va, ADEL); return None }
        let pa = self.place(va, false)?;
        Some(if pa < 0x80_0000 { guard(h, pa); h.ram.r16(pa) } else { (h.read(pa & !3) >> ((2 - (pa & 2)) * 8)) as u16 })
    }
    #[inline(always)]
    fn r32(&mut self, h: &mut Hw, va: u32) -> Read<u32> {
        if va & 3 != 0 { self.bad_address(va, ADEL); return None }
        let pa = self.place(va, false)?;
        Some(if pa < 0x80_0000 { guard(h, pa); h.ram.r32(pa) } else { h.read(pa) })
    }
    #[inline(always)]
    fn r64(&mut self, h: &mut Hw, va: u32) -> Read<u64> {
        if va & 7 != 0 { self.bad_address(va, ADEL); return None }
        let pa = self.place(va, false)?;
        Some(if pa < 0x80_0000 { guard(h, pa); h.ram.r64(pa) } else { (h.read(pa) as u64) << 32 | h.read(pa + 4) as u64 })
    }
    #[inline(always)]
    fn w8(&mut self, h: &mut Hw, va: u32, v: u32) {
        let Some(pa) = self.place(va, true) else { return };
        if pa < 0x80_0000 { guard(h, pa); h.ram.w8(pa, v as u8) } else { let k = (3 - (pa & 3)) * 8; h.write(pa & !3, v << k, 0xFF << k) }
    }
    #[inline(always)]
    fn w16(&mut self, h: &mut Hw, va: u32, v: u32) {
        if va & 1 != 0 { return self.bad_address(va, ADES) }
        let Some(pa) = self.place(va, true) else { return };
        if pa < 0x80_0000 { guard(h, pa); h.ram.w16(pa, v as u16) } else { let k = (2 - (pa & 2)) * 8; h.write(pa & !3, v << k, 0xFFFF << k) }
    }
    #[inline(always)]
    fn w32(&mut self, h: &mut Hw, va: u32, v: u32) {
        if va & 3 != 0 { return self.bad_address(va, ADES) }
        let Some(pa) = self.place(va, true) else { return };
        if pa < 0x80_0000 { guard(h, pa); h.ram.w32(pa, v) } else { h.write(pa, v, !0) }
    }
    #[inline(always)]
    fn w64(&mut self, h: &mut Hw, va: u32, v: u64) {
        if va & 7 != 0 { return self.bad_address(va, ADES) }
        let Some(pa) = self.place(va, true) else { return };
        if pa < 0x80_0000 { guard(h, pa); h.ram.w64(pa, v) } else { h.write(pa, (v >> 32) as u32, !0); h.write(pa + 4, v as u32, !0) }
    }

    // --- Exécution ---

    pub fn run(&mut self, h: &mut Hw) {
        while h.now < h.next { self.step(h) }
    }

    #[inline(always)]
    pub fn step(&mut self, h: &mut Hw) {
        h.now += PACE;
        self.at = self.pc;
        self.slot = self.jumped;
        self.jumped = false;
        let i = if self.pc >> 12 == self.page { h.ram.r32(self.base | self.pc & 0xFFF) } else {
            match self.fetch(h) { Some(i) => i, None => return }
        };
        self.pc = self.next;
        self.next = self.next.wrapping_add(4);
        self.exec(h, i);
    }
    #[cold]
    fn fetch(&mut self, h: &mut Hw) -> Read<u32> {
        if self.pc & 3 != 0 { self.bad_address(self.pc, ADEL); return None }
        let pa = self.place(self.pc, false)?;
        if pa < 0x80_0000 {
            (self.page, self.base) = (self.pc >> 12, pa & !0xFFF);
            Some(h.ram.r32(pa))
        } else {
            Some(h.read(pa))
        }
    }
    /// À oublier dès que les pages changent.
    pub fn flush(&mut self) { self.page = !0 }

    #[inline(always)]
    fn set(&mut self, r: usize, v: u64) { self.r[r] = v; self.r[0] = 0 }
    #[inline(always)]
    fn set32(&mut self, r: usize, v: u32) { self.set(r, sx(v)) }

    #[inline(always)]
    fn jump(&mut self, h: &mut Hw, to: u32) {
        self.jumped = true;
        self.next = to;
        // Le jeu attend, en tournant sur place : on passe directement à la suite des évènements.
        if to == self.at && h.ram.r32(self.at.wrapping_add(4)) == 0 && self.at >> 30 == 2 && h.next > h.now { h.now = h.next }
    }
    #[inline(always)]
    pub fn branch(&mut self, h: &mut Hw, i: u32, yes: bool) {
        if yes { let to = self.pc.wrapping_add((i as i16 as i32 as u32) << 2); self.jump(h, to) } else { self.jumped = true }
    }
    /// Un saut « probable » : sans lui, l'instruction qui suit ne se fait pas non plus.
    #[inline(always)]
    pub fn likely(&mut self, h: &mut Hw, i: u32, yes: bool) {
        if yes { return self.branch(h, i, true) }
        self.pc = self.next;
        self.next = self.next.wrapping_add(4);
    }

    #[inline(always)]
    fn exec(&mut self, h: &mut Hw, i: u32) {
        let (rs, rt) = ((i >> 21 & 31) as usize, (i >> 16 & 31) as usize);
        let (s, t) = (self.r[rs], self.r[rt]);
        let imm = i as i16 as i64 as u64;
        let va = (s as u32).wrapping_add(imm as u32);
        match i >> 26 {
            0 => self.special(h, i, s, t),
            1 => {
                let yes = if rt & 1 != 0 { s as i64 >= 0 } else { (s as i64) < 0 };
                match rt {
                    0 | 1 => self.branch(h, i, yes),
                    2 | 3 => self.likely(h, i, yes),
                    16 | 17 => { self.set32(31, self.next); self.branch(h, i, yes) }
                    18 | 19 => { self.set32(31, self.next); self.likely(h, i, yes) }
                    8 => if s as i64 >= imm as i64 { self.raise(TRAP) },
                    9 => if s >= imm { self.raise(TRAP) },
                    10 => if (s as i64) < imm as i64 { self.raise(TRAP) },
                    11 => if s < imm { self.raise(TRAP) },
                    12 => if s == imm { self.raise(TRAP) },
                    14 => if s != imm { self.raise(TRAP) },
                    _ => self.raise(RESERVED),
                }
            }
            2 => { let to = self.pc & 0xF000_0000 | (i & 0x3FF_FFFF) << 2; self.jump(h, to) }
            3 => { self.set32(31, self.next); let to = self.pc & 0xF000_0000 | (i & 0x3FF_FFFF) << 2; self.jump(h, to) }
            4 => self.branch(h, i, s == t),
            5 => self.branch(h, i, s != t),
            6 => self.branch(h, i, s as i64 <= 0),
            7 => self.branch(h, i, s as i64 > 0),
            8 => match (s as i32).checked_add(imm as i32) { Some(v) => self.set32(rt, v as u32), None => self.raise(OVERFLOW) },
            9 => self.set32(rt, (s as u32).wrapping_add(imm as u32)),
            10 => self.set(rt, ((s as i64) < imm as i64) as u64),
            11 => self.set(rt, (s < imm) as u64),
            12 => self.set(rt, s & i as u16 as u64),
            13 => self.set(rt, s | i as u16 as u64),
            14 => self.set(rt, s ^ i as u16 as u64),
            15 => self.set32(rt, i << 16),
            16 => self.cop0(h, i),
            17 => if self.c[STATUS] >> 29 & 1 == 0 { self.unusable(1) } else { self.cop1(h, i) },
            18 => if self.c[STATUS] >> 30 & 1 == 0 { self.unusable(2) } else {
                // Une puce absente : elle ne garde que la dernière valeur.
                match rs { 0 | 1 => { let v = self.c[7]; self.set(rt, if rs == 0 { sx(v as u32) } else { v }) } 4 | 5 | 6 => self.c[7] = t, _ => {} }
            },
            20 => self.likely(h, i, s == t),
            21 => self.likely(h, i, s != t),
            22 => self.likely(h, i, s as i64 <= 0),
            23 => self.likely(h, i, s as i64 > 0),
            24 => match (s as i64).checked_add(imm as i64) { Some(v) => self.set(rt, v as u64), None => self.raise(OVERFLOW) },
            25 => self.set(rt, s.wrapping_add(imm)),
            26 => if let Some(v) = self.r64(h, va & !7) { let k = (va & 7) * 8; self.set(rt, v << k | t & ((1u64 << k) - 1)) },
            27 => if let Some(v) = self.r64(h, va & !7) { let k = (7 - (va & 7)) * 8; self.set(rt, v >> k | t & !(!0 >> k)) },
            32 => if let Some(v) = self.r8(h, va) { self.set(rt, v as i8 as i64 as u64) },
            33 => if let Some(v) = self.r16(h, va) { self.set(rt, v as i16 as i64 as u64) },
            34 => if let Some(v) = self.r32(h, va & !3) { let k = (va & 3) * 8; self.set32(rt, v << k | t as u32 & ((1u32 << k) - 1)) },
            35 => if let Some(v) = self.r32(h, va) { self.set32(rt, v) },
            36 => if let Some(v) = self.r8(h, va) { self.set(rt, v as u64) },
            37 => if let Some(v) = self.r16(h, va) { self.set(rt, v as u64) },
            38 => if let Some(v) = self.r32(h, va & !3) {
                let k = (3 - (va & 3)) * 8;
                self.set32(rt, v >> k | t as u32 & !(!0 >> k));
            },
            39 => if let Some(v) = self.r32(h, va) { self.set(rt, v as u64) },
            40 => self.w8(h, va, t as u32),
            41 => self.w16(h, va, t as u32),
            42 => if let Some(v) = self.r32(h, va & !3) { let k = (va & 3) * 8; self.w32(h, va & !3, t as u32 >> k | v & !(!0 >> k)) },
            43 => self.w32(h, va, t as u32),
            44 => if let Some(v) = self.r64(h, va & !7) { let k = (va & 7) * 8; self.w64(h, va & !7, t >> k | v & !(!0 >> k)) },
            45 => if let Some(v) = self.r64(h, va & !7) { let k = (7 - (va & 7)) * 8; self.w64(h, va & !7, t << k | v & ((1u64 << k) - 1)) },
            46 => if let Some(v) = self.r32(h, va & !3) { let k = (3 - (va & 3)) * 8; self.w32(h, va & !3, (t as u32) << k | v & ((1u32 << k) - 1)) },
            // Les caches ne sont pas imités : la mémoire est toujours à jour.
            47 => {}
            48 => if let Some(v) = self.r32(h, va) { self.set32(rt, v); self.linked = true; self.c[17] = (va as u64 & 0x1FFF_FFFF) >> 4 },
            52 => if let Some(v) = self.r64(h, va) { self.set(rt, v); self.linked = true; self.c[17] = (va as u64 & 0x1FFF_FFFF) >> 4 },
            56 => { if self.linked { self.w32(h, va, t as u32) } self.set(rt, self.linked as u64) }
            60 => { if self.linked { self.w64(h, va, t) } self.set(rt, self.linked as u64) }
            49 | 53 | 57 | 61 if self.c[STATUS] >> 29 & 1 == 0 => self.unusable(1),
            49 => if let Some(v) = self.r32(h, va) { self.fset32(rt, v) },
            53 => if let Some(v) = self.r64(h, va) { self.fset64(rt, v) },
            57 => { let v = self.f32(rt); self.w32(h, va, v) }
            61 => { let v = self.f64(rt); self.w64(h, va, v) }
            55 => if let Some(v) = self.r64(h, va) { self.set(rt, v) },
            63 => self.w64(h, va, t),
            _ => self.raise(RESERVED),
        }
    }

    #[inline(always)]
    fn special(&mut self, h: &mut Hw, i: u32, s: u64, t: u64) {
        let (rd, sa) = ((i >> 11 & 31) as usize, i >> 6 & 31);
        let (s32, t32) = (s as u32, t as u32);
        match i & 63 {
            0 => self.set32(rd, t32 << sa),
            2 => self.set32(rd, t32 >> sa),
            // Le décalage signé laisse passer les bits du haut : c'est un défaut de la puce.
            3 => self.set32(rd, (t as i64 >> sa) as u32),
            4 => self.set32(rd, t32 << (s & 31)),
            6 => self.set32(rd, t32 >> (s & 31)),
            7 => self.set32(rd, (t as i64 >> (s & 31)) as u32),
            8 => self.jump(h, s32),
            9 => { self.set32(rd, self.next); self.jump(h, s32) }
            12 => self.raise(SYSCALL),
            13 => self.raise(BREAK),
            15 => {}
            16 => self.set(rd, self.hi),
            17 => self.hi = s,
            18 => self.set(rd, self.lo),
            19 => self.lo = s,
            20 => self.set(rd, t << (s & 63)),
            22 => self.set(rd, t >> (s & 63)),
            23 => self.set(rd, (t as i64 >> (s & 63)) as u64),
            24 => { let v = s32 as i32 as i64 * t32 as i32 as i64; (self.lo, self.hi) = (sx(v as u32), sx((v >> 32) as u32)); h.now += 4 }
            25 => { let v = s32 as u64 * t32 as u64; (self.lo, self.hi) = (sx(v as u32), sx((v >> 32) as u32)); h.now += 4 }
            26 => {
                let (a, b) = (s32 as i32, t32 as i32);
                (self.lo, self.hi) = if b == 0 { (if a < 0 { 1 } else { !0 }, a as i64 as u64) } else { (a.wrapping_div(b) as i64 as u64, a.wrapping_rem(b) as i64 as u64) };
                h.now += 36;
            }
            27 => {
                (self.lo, self.hi) = if t32 == 0 { (!0, sx(s32)) } else { (sx(s32 / t32), sx(s32 % t32)) };
                h.now += 36;
            }
            28 => { let v = s as i64 as i128 * t as i64 as i128; (self.lo, self.hi) = (v as u64, (v >> 64) as u64); h.now += 7 }
            29 => { let v = s as u128 * t as u128; (self.lo, self.hi) = (v as u64, (v >> 64) as u64); h.now += 7 }
            30 => {
                let (a, b) = (s as i64, t as i64);
                (self.lo, self.hi) = if b == 0 { (if a < 0 { 1 } else { !0 }, s) } else { (a.wrapping_div(b) as u64, a.wrapping_rem(b) as u64) };
                h.now += 68;
            }
            31 => { (self.lo, self.hi) = if t == 0 { (!0, s) } else { (s / t, s % t) }; h.now += 68 }
            32 => match (s32 as i32).checked_add(t32 as i32) { Some(v) => self.set32(rd, v as u32), None => self.raise(OVERFLOW) },
            33 => self.set32(rd, s32.wrapping_add(t32)),
            34 => match (s32 as i32).checked_sub(t32 as i32) { Some(v) => self.set32(rd, v as u32), None => self.raise(OVERFLOW) },
            35 => self.set32(rd, s32.wrapping_sub(t32)),
            36 => self.set(rd, s & t),
            37 => self.set(rd, s | t),
            38 => self.set(rd, s ^ t),
            39 => self.set(rd, !(s | t)),
            42 => self.set(rd, ((s as i64) < t as i64) as u64),
            43 => self.set(rd, (s < t) as u64),
            44 => match (s as i64).checked_add(t as i64) { Some(v) => self.set(rd, v as u64), None => self.raise(OVERFLOW) },
            45 => self.set(rd, s.wrapping_add(t)),
            46 => match (s as i64).checked_sub(t as i64) { Some(v) => self.set(rd, v as u64), None => self.raise(OVERFLOW) },
            47 => self.set(rd, s.wrapping_sub(t)),
            48 => if s as i64 >= t as i64 { self.raise(TRAP) },
            49 => if s >= t { self.raise(TRAP) },
            50 => if (s as i64) < t as i64 { self.raise(TRAP) },
            51 => if s < t { self.raise(TRAP) },
            52 => if s == t { self.raise(TRAP) },
            54 => if s != t { self.raise(TRAP) },
            56 => self.set(rd, t << sa),
            58 => self.set(rd, t >> sa),
            59 => self.set(rd, (t as i64 >> sa) as u64),
            60 => self.set(rd, t << (sa + 32)),
            62 => self.set(rd, t >> (sa + 32)),
            63 => self.set(rd, (t as i64 >> (sa + 32)) as u64),
            _ => self.raise(RESERVED),
        }
    }

    // --- Coprocesseur du système ---

    fn cop0(&mut self, h: &mut Hw, i: u32) {
        let (rt, rd) = ((i >> 16 & 31) as usize, (i >> 11 & 31) as usize);
        match i >> 21 & 31 {
            0 => { let v = self.c0_read(h, rd); self.set32(rt, v as u32) }
            1 => { let v = self.c0_read(h, rd); self.set(rt, v) }
            4 => { let v = sx(self.r[rt] as u32); self.c0_write(h, rd, v) }
            5 => { let v = self.r[rt]; self.c0_write(h, rd, v) }
            16.. => match i & 63 {
                1 => {
                    let e = self.tlb[self.c[0] as usize & 31];
                    let global = e[2] & e[3] & 1;
                    (self.c[5], self.c[10], self.c[2], self.c[3]) = (e[0], e[1], e[2] & !1 | global, e[3] & !1 | global);
                }
                2 => self.tlb_write(self.c[0] as usize & 31),
                6 => { let k = self.random(h); self.tlb_write(k) }
                8 => {
                    let hi = self.c[10];
                    let at = self.tlb.iter().position(|e| {
                        let mask = e[0] as u32 & 0x1FF_E000 | 0x1FFF;
                        (hi as u32 ^ e[1] as u32) & !mask == 0 && (e[2] & e[3] & 1 != 0 || (hi ^ e[1]) & 0xFF == 0)
                    });
                    self.c[0] = at.map_or(0x8000_0000, |k| k as u64);
                }
                24 => {
                    if self.c[STATUS] & 4 != 0 { self.pc = self.c[30] as u32; self.c[STATUS] &= !4 } else { self.pc = self.c[EPC] as u32; self.c[STATUS] &= !2 }
                    (self.next, self.jumped, self.linked) = (self.pc.wrapping_add(4), false, false);
                    h.check = true;
                    h.next = h.next.min(h.now);
                }
                _ => {}
            },
            _ => self.raise(RESERVED),
        }
    }
    fn random(&self, h: &Hw) -> usize {
        let wired = (self.c[6] & 63).min(31);
        (31 - (h.now / PACE) % (32 - wired)) as usize
    }
    fn tlb_write(&mut self, k: usize) {
        let mask = self.c[5] & 0x1FF_E000;
        self.tlb[k] = [mask, self.c[10] & !mask & !0x1F00, self.c[2] & 0x3FF_FFFF, self.c[3] & 0x3FF_FFFF];
        self.flush();
    }
    fn c0_read(&mut self, h: &mut Hw, r: usize) -> u64 {
        match r {
            1 => self.random(h) as u64,
            9 => h.count() as u64,
            _ => self.c[r],
        }
    }
    fn c0_write(&mut self, h: &mut Hw, r: usize, v: u64) {
        match r {
            0 => self.c[0] = v & 0x8000_003F,
            1 | 8 | 15 => {}
            2 | 3 => self.c[r] = v & 0x3FFF_FFFF,
            4 => self.c[4] = v & !0x7F_FFFF | self.c[4] & 0x7F_FFFF,
            5 => self.c[5] = v & 0x1FF_E000,
            6 => self.c[6] = v & 63,
            9 => h.set_count(v as u32),
            10 => { self.c[10] = v & !0x1F00; self.flush() }
            11 => { self.c[11] = v; self.c[CAUSE] &= !0x8000; h.set_compare(v as u32) }
            STATUS => { self.c[STATUS] = v & 0xFFFF_FFFF; h.check = true; h.next = h.next.min(h.now) }
            CAUSE => { self.c[CAUSE] = self.c[CAUSE] & !0x300 | v & 0x300; h.check = true; h.next = h.next.min(h.now) }
            16 => self.c[16] = self.c[16] & !0x0F00_800F | v & 0x0F00_800F,
            20 => self.c[20] = v & !0x1_FFFF_FFFF | self.c[20] & 0x1_FFFF_FFFF,
            _ => self.c[r] = v,
        }
    }
}
