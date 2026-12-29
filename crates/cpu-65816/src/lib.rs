//! Processeur WDC 65C816 de la Super Nintendo et de la puce SA-1, accès par accès.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub trait Bus {
    fn read(&mut self, a: u32) -> u8;
    fn write(&mut self, a: u32, v: u8);
    fn idle(&mut self);
    /// Juste avant le dernier cycle d'une instruction : le moment où les interruptions se relèvent, selon l'état `p`.
    fn last(&mut self, p: u8);
    /// Une interruption passera après cette instruction.
    fn pending(&self) -> bool;
    /// Une interruption vient de réveiller le processeur.
    fn woken(&mut self) -> bool;
    fn branched(&mut self) {}
    fn jumped(&mut self) {}
}

pub const C: u8 = 1;
pub const Z: u8 = 2;
pub const I: u8 = 4;
pub const D: u8 = 8;
pub const X: u8 = 16;
pub const M: u8 = 32;
pub const V: u8 = 64;
pub const N: u8 = 128;

/// Adresse d'une donnée et façon de passer à l'octet suivant.
#[derive(Clone, Copy)]
struct Ea(u32, u32);
impl Ea {
    fn at(self, i: u32) -> u32 {
        self.0 & !self.1 | self.0.wrapping_add(i) & self.1
    }
}
const LONG: u32 = 0xFF_FFFF;
const BANK: u32 = 0xFFFF;

#[derive(Clone, Copy, PartialEq)]
enum Index { No, X, Y }

#[derive(Clone, Copy)]
enum Alu { Ora, And, Eor, Adc, Bit, Lda, Cmp, Sbc, Ldx, Ldy, Cpx, Cpy }
#[derive(Clone, Copy)]
enum Mod { Asl, Rol, Lsr, Ror, Dec, Inc, Tsb, Trb }

const MATH: [Alu; 8] = [Alu::Ora, Alu::And, Alu::Eor, Alu::Adc, Alu::Bit, Alu::Lda, Alu::Cmp, Alu::Sbc];
const MODIFY: [Mod; 8] = [Mod::Asl, Mod::Rol, Mod::Lsr, Mod::Ror, Mod::Tsb, Mod::Trb, Mod::Dec, Mod::Inc];

pub struct Cpu {
    pub a: u16,
    pub x: u16,
    pub y: u16,
    pub s: u16,
    pub d: u16,
    pub b: u8,
    pub pb: u8,
    pub pc: u16,
    pub p: u8,
    pub e: bool,
    pub waiting: bool,
    pub stopped: bool,
}
persist!(Cpu { a, x, y, s, d, b, pb, pc, p, e, waiting, stopped });

impl Default for Cpu {
    fn default() -> Self {
        Self { a: 0, x: 0, y: 0, s: 0x1FF, d: 0, b: 0, pb: 0, pc: 0, p: 0x34, e: true, waiting: false, stopped: false }
    }
}

impl Cpu {
    fn is(&self, f: u8) -> bool {
        self.p & f != 0
    }
    fn flag(&mut self, f: u8, on: bool) {
        self.p = if on { self.p | f } else { self.p & !f };
    }
    fn nz(&mut self, v: u16, wide: bool) {
        let v = if wide { v } else { v << 8 };
        self.p = self.p & !(N | Z) | (v >> 8) as u8 & N | if v == 0 { Z } else { 0 };
    }
    pub fn set_p(&mut self, p: u8) {
        self.p = if self.e { p | X | M } else { p };
        if self.is(X) {
            self.x &= 0xFF;
            self.y &= 0xFF;
        }
    }
    fn stack_page(&mut self) {
        if self.e {
            self.s = 0x100 | self.s & 0xFF;
        }
    }
    pub fn at(&self) -> u32 {
        (self.pb as u32) << 16 | self.pc as u32
    }

    fn fetch(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.at());
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn fetch16(&mut self, b: &mut impl Bus) -> u16 {
        u16::from_le_bytes([self.fetch(b), self.fetch(b)])
    }
    fn fetch24(&mut self, b: &mut impl Bus) -> u32 {
        let low = self.fetch16(b) as u32;
        low | (self.fetch(b) as u32) << 16
    }
    fn push(&mut self, b: &mut impl Bus, v: u8) {
        b.write(self.s as u32, v);
        self.s = self.s.wrapping_sub(1);
        self.stack_page();
    }
    fn pull(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        self.stack_page();
        b.read(self.s as u32)
    }
    /// Les nouvelles instructions débordent de la page 1, même en mode 6502.
    fn push_free(&mut self, b: &mut impl Bus, v: u8) {
        b.write(self.s as u32, v);
        self.s = self.s.wrapping_sub(1);
    }
    fn pull_free(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        b.read(self.s as u32)
    }
    fn idle_irq(&mut self, b: &mut impl Bus) {
        b.last(self.p);
        if b.pending() { _ = b.read(self.at()) } else { b.idle() }
    }

    fn index(&self, i: Index) -> u16 {
        match i { Index::No => 0, Index::X => self.x, Index::Y => self.y }
    }
    fn direct_at(&self, offset: u16) -> Ea {
        if self.e && self.d & 0xFF == 0 {
            Ea((self.d | offset & 0xFF) as u32, 0xFF)
        } else {
            Ea(self.d.wrapping_add(offset) as u32, BANK)
        }
    }
    fn direct(&mut self, b: &mut impl Bus) -> u16 {
        let u = self.fetch(b) as u16;
        if self.d & 0xFF != 0 {
            b.idle();
        }
        u
    }
    fn direct_ea(&mut self, b: &mut impl Bus, i: Index) -> Ea {
        let u = self.direct(b);
        if i != Index::No {
            b.idle();
        }
        self.direct_at(u.wrapping_add(self.index(i)))
    }
    fn word(b: &mut impl Bus, e: Ea) -> u16 {
        u16::from_le_bytes([b.read(e.at(0)), b.read(e.at(1))])
    }
    fn data(&self, a: u32) -> Ea {
        Ea(((self.b as u32) << 16).wrapping_add(a) & LONG, LONG)
    }
    /// Adresse indexée, avec le cycle de correction que les écritures paient toujours.
    fn indexed(&mut self, b: &mut impl Bus, base: u16, i: Index, always: bool) -> Ea {
        let n = self.index(i);
        if i != Index::No && (always || !self.is(X) || base >> 8 != base.wrapping_add(n) >> 8) {
            b.idle();
        }
        self.data(base as u32 + n as u32)
    }
    fn absolute(&mut self, b: &mut impl Bus, i: Index, always: bool) -> Ea {
        let base = self.fetch16(b);
        self.indexed(b, base, i, always)
    }
    /// Adresse des huit opérations de l'accumulateur, selon les cinq bits bas du code.
    fn math_ea(&mut self, b: &mut impl Bus, code: u8, write: bool) -> Ea {
        match code & 31 {
            0x01 => {
                let u = self.direct(b);
                b.idle();
                let at = u.wrapping_add(self.x);
                // Avec une page directe non alignée, le poids fort reste dans la page.
                let e = if self.e && self.d & 0xFF != 0 { Ea(self.d.wrapping_add(at) as u32, 0xFF) } else { self.direct_at(at) };
                let v = Self::word(b, e);
                self.data(v as u32)
            }
            0x03 | 0x13 => {
                let u = self.fetch(b) as u16;
                b.idle();
                let e = Ea(self.s.wrapping_add(u) as u32, BANK);
                if code & 0x10 == 0 {
                    return e;
                }
                let v = Self::word(b, e);
                b.idle();
                self.data(v as u32 + self.y as u32)
            }
            0x05 => self.direct_ea(b, Index::No),
            0x15 => self.direct_ea(b, Index::X),
            0x07 | 0x17 => {
                let u = self.direct(b);
                let e = Ea(self.d.wrapping_add(u) as u32, BANK);
                let low = Self::word(b, e) as u32;
                let v = low | (b.read(e.at(2)) as u32) << 16;
                Ea(v + if code & 0x10 != 0 { self.y as u32 } else { 0 } & LONG, LONG)
            }
            0x0D => self.absolute(b, Index::No, write),
            0x19 => self.absolute(b, Index::Y, write),
            0x1D => self.absolute(b, Index::X, write),
            0x0F | 0x1F => {
                let v = self.fetch24(b);
                Ea(v + if code & 0x10 != 0 { self.x as u32 } else { 0 } & LONG, LONG)
            }
            _ => {
                // 11 : (d),y ; 12 : (d)
                let u = self.direct(b);
                let e = self.direct_at(u);
                let v = Self::word(b, e);
                self.indexed(b, v, if code & 31 == 0x11 { Index::Y } else { Index::No }, write)
            }
        }
    }

    fn load(&mut self, b: &mut impl Bus, e: Ea, wide: bool) -> u16 {
        if !wide {
            b.last(self.p);
            return b.read(e.at(0)) as u16;
        }
        let low = b.read(e.at(0));
        b.last(self.p);
        u16::from_le_bytes([low, b.read(e.at(1))])
    }
    fn store(&mut self, b: &mut impl Bus, e: Ea, v: u16, wide: bool) {
        if wide {
            b.write(e.at(0), v as u8);
            b.last(self.p);
            b.write(e.at(1), (v >> 8) as u8);
        } else {
            b.last(self.p);
            b.write(e.at(0), v as u8);
        }
    }
    fn immediate(&mut self, b: &mut impl Bus, wide: bool) -> u16 {
        if !wide {
            b.last(self.p);
            return self.fetch(b) as u16;
        }
        let low = self.fetch(b);
        b.last(self.p);
        u16::from_le_bytes([low, self.fetch(b)])
    }

    fn set_a(&mut self, v: u16, wide: bool) {
        self.a = if wide { v } else { self.a & 0xFF00 | v & 0xFF };
        self.nz(v, wide);
    }
    fn compare(&mut self, r: u16, v: u16, wide: bool) {
        let mask = if wide { 0xFFFF } else { 0xFF };
        self.flag(C, r & mask >= v);
        self.nz(r.wrapping_sub(v), wide);
    }
    fn add(&mut self, v: u16, wide: bool, subtract: bool) {
        let (mask, top) = if wide { (0xFFFF, 0x8000) } else { (0xFFu32, 0x80u32) };
        let a = self.a as u32 & mask;
        let v = if subtract { !v as u32 & mask } else { v as u32 };
        let mut carry = self.is(C) as u32;
        let mut r;
        let overflow;
        if !self.is(D) {
            r = a + v + carry;
            overflow = !(a ^ v) & (a ^ r) & top != 0;
            carry = (r > mask) as u32;
        } else {
            r = 0;
            let mut raw = 0;
            for shift in (0..if wide { 16 } else { 8 }).step_by(4) {
                let mut digit = (a >> shift & 15) + (v >> shift & 15) + carry;
                raw = r | digit << shift;
                if subtract {
                    if digit <= 15 {
                        digit = digit.wrapping_sub(6);
                        carry = 0;
                    } else {
                        carry = 1;
                    }
                } else {
                    carry = (digit > 9) as u32;
                    if digit > 9 {
                        digit += 6;
                    }
                }
                r |= (digit & 15) << shift;
            }
            // Le débordement se juge avant la correction du dernier chiffre.
            overflow = !(a ^ v) & (a ^ raw) & top != 0;
        }
        self.flag(V, overflow);
        self.flag(C, carry != 0);
        self.set_a((r & mask) as u16, wide);
    }

    fn alu(&mut self, op: Alu, v: u16, wide: bool) {
        match op {
            Alu::Ora => self.set_a(self.a | v, wide),
            Alu::And => self.set_a(self.a & v, wide),
            Alu::Eor => self.set_a(self.a ^ v, wide),
            Alu::Lda => self.set_a(v, wide),
            Alu::Adc => self.add(v, wide, false),
            Alu::Sbc => self.add(v, wide, true),
            Alu::Cmp => self.compare(self.a, v, wide),
            Alu::Cpx => self.compare(self.x, v, wide),
            Alu::Cpy => self.compare(self.y, v, wide),
            Alu::Ldx => {
                self.x = v;
                self.nz(v, wide);
            }
            Alu::Ldy => {
                self.y = v;
                self.nz(v, wide);
            }
            Alu::Bit => {
                let top = if wide { (v >> 8) as u8 } else { v as u8 };
                self.p = self.p & !(N | V) | top & (N | V);
                self.zero(v, wide);
            }
        }
    }
    fn zero(&mut self, v: u16, wide: bool) {
        self.flag(Z, v & self.a & if wide { 0xFFFF } else { 0xFF } == 0);
    }

    fn change(&mut self, op: Mod, v: u16, wide: bool) -> u16 {
        let (top, mask) = if wide { (0x8000, 0xFFFF) } else { (0x80, 0xFF) };
        let carry = self.is(C) as u16;
        let r = match op {
            Mod::Asl | Mod::Rol => {
                self.flag(C, v & top != 0);
                v << 1 | if matches!(op, Mod::Rol) { carry } else { 0 }
            }
            Mod::Lsr | Mod::Ror => {
                self.flag(C, v & 1 != 0);
                (v & mask) >> 1 | if matches!(op, Mod::Ror) && carry != 0 { top } else { 0 }
            }
            Mod::Dec => v.wrapping_sub(1),
            Mod::Inc => v.wrapping_add(1),
            Mod::Tsb | Mod::Trb => {
                self.zero(v, wide);
                return if matches!(op, Mod::Tsb) { v | self.a } else { v & !self.a };
            }
        };
        self.nz(r, wide);
        r & mask
    }
    fn modify(&mut self, b: &mut impl Bus, e: Ea, op: Mod, wide: bool) {
        let mut v = b.read(e.at(0)) as u16;
        if wide {
            v |= (b.read(e.at(1)) as u16) << 8;
        }
        b.idle();
        let v = self.change(op, v, wide);
        if wide {
            b.write(e.at(1), (v >> 8) as u8);
        }
        b.last(self.p);
        b.write(e.at(0), v as u8);
    }

    fn branch(&mut self, b: &mut impl Bus, take: bool) {
        if !take {
            b.last(self.p);
            self.fetch(b);
            return;
        }
        let u = self.fetch(b) as i8 as u16;
        let to = self.pc.wrapping_add(u);
        if self.e && self.pc >> 8 != to >> 8 {
            b.idle();
        }
        b.last(self.p);
        b.idle();
        self.pc = to;
        b.branched();
    }
    fn jump(&mut self, b: &mut impl Bus, to: u32) {
        (self.pb, self.pc) = ((to >> 16) as u8, to as u16);
        b.jumped();
    }
    fn near(&mut self, b: &mut impl Bus, to: u16) {
        self.pc = to;
        b.jumped();
    }
    fn vector(&mut self, b: &mut impl Bus, vector: u16, p: u8) {
        if !self.e {
            self.push(b, self.pb);
        }
        self.push(b, (self.pc >> 8) as u8);
        self.push(b, self.pc as u8);
        self.push(b, p);
        self.p = self.p & !D | I;
        let low = b.read(vector as u32);
        b.last(self.p);
        self.pc = u16::from_le_bytes([low, b.read(vector as u32 + 1)]);
        self.pb = 0;
    }
    /// Interruption dont l'adresse vient d'un registre, comme sur le SA-1.
    pub fn interrupt_at(&mut self, b: &mut impl Bus, to: u16) {
        b.read(self.at());
        b.idle();
        let p = if self.e { self.p & !0x10 } else { self.p };
        if !self.e {
            self.push(b, self.pb);
        }
        self.push(b, (self.pc >> 8) as u8);
        self.push(b, self.pc as u8);
        self.push(b, p);
        self.p = self.p & !D | I;
        (self.pb, self.pc) = (0, to);
    }
    pub fn interrupt(&mut self, b: &mut impl Bus, vector: u16) {
        b.read(self.at());
        b.idle();
        let p = if self.e { self.p & !0x10 } else { self.p };
        self.vector(b, vector, p);
        b.jumped();
    }

    fn transfer(&mut self, b: &mut impl Bus, v: u16, wide: bool) -> u16 {
        self.idle_irq(b);
        self.nz(v, wide);
        v
    }
    fn push_reg(&mut self, b: &mut impl Bus, v: u16, wide: bool) {
        b.idle();
        if wide {
            self.push(b, (v >> 8) as u8);
        }
        b.last(self.p);
        self.push(b, v as u8);
    }
    fn pull_reg(&mut self, b: &mut impl Bus, wide: bool) -> u16 {
        b.idle();
        b.idle();
        let v = if wide {
            let low = self.pull(b);
            b.last(self.p);
            u16::from_le_bytes([low, self.pull(b)])
        } else {
            b.last(self.p);
            self.pull(b) as u16
        };
        self.nz(v, wide);
        v
    }
    fn push_free16(&mut self, b: &mut impl Bus, v: u16) {
        self.push_free(b, (v >> 8) as u8);
        b.last(self.p);
        self.push_free(b, v as u8);
        self.stack_page();
    }

    /// Une instruction, ou un tour d'attente.
    pub fn step(&mut self, b: &mut impl Bus) {
        if self.waiting || self.stopped {
            b.last(self.p);
            b.idle();
            if self.waiting && b.woken() {
                self.waiting = false;
                b.idle();
            }
            return;
        }
        let (m, x) = (!self.is(M), !self.is(X));
        let code = self.fetch(b);
        match code {
            // Calculs sur l'accumulateur.
            0x89 => {
                let v = self.immediate(b, m);
                self.zero(v, m);
            }
            _ if matches!(code & 31, 1 | 3 | 5 | 7 | 9 | 0xD | 0xF | 0x11 | 0x12 | 0x13 | 0x15 | 0x17 | 0x19 | 0x1D | 0x1F) => {
                if code >> 5 == 4 {
                    let e = self.math_ea(b, code, true);
                    return self.store(b, e, self.a, m);
                }
                let v = if code & 31 == 9 { self.immediate(b, m) } else {
                    let e = self.math_ea(b, code, false);
                    self.load(b, e, m)
                };
                self.alu(MATH[code as usize >> 5], v, m);
            }
            0x24 | 0x34 | 0x2C | 0x3C => {
                let i = if code & 0x10 != 0 { Index::X } else { Index::No };
                let e = if code & 8 == 0 { self.direct_ea(b, i) } else { self.absolute(b, i, false) };
                let v = self.load(b, e, m);
                self.alu(Alu::Bit, v, m);
            }

            // Lectures, comparaisons et écritures des index.
            0xA0 | 0xA2 | 0xC0 | 0xE0 => {
                let v = self.immediate(b, x);
                self.alu(match code { 0xA0 => Alu::Ldy, 0xA2 => Alu::Ldx, 0xC0 => Alu::Cpy, _ => Alu::Cpx }, v, x);
            }
            0xA4 | 0xAC | 0xB4 | 0xBC | 0xA6 | 0xAE | 0xB6 | 0xBE | 0xC4 | 0xCC | 0xE4 | 0xEC => {
                let i = match (code & 0x10 != 0, code & 2 != 0) { (false, _) => Index::No, (_, false) => Index::X, _ => Index::Y };
                let e = if code & 8 == 0 { self.direct_ea(b, i) } else { self.absolute(b, i, false) };
                let v = self.load(b, e, x);
                self.alu(match code >> 4 { 0xC => Alu::Cpy, 0xE => Alu::Cpx, _ if code & 2 != 0 => Alu::Ldx, _ => Alu::Ldy }, v, x);
            }
            0x84 | 0x86 | 0x8C | 0x8E | 0x94 | 0x96 => {
                let i = match code { 0x94 => Index::X, 0x96 => Index::Y, _ => Index::No };
                let e = if code & 8 == 0 { self.direct_ea(b, i) } else { self.absolute(b, i, true) };
                self.store(b, e, if code & 2 != 0 { self.x } else { self.y }, x);
            }
            0x64 | 0x74 | 0x9C | 0x9E => {
                let i = if matches!(code, 0x74 | 0x9E) { Index::X } else { Index::No };
                let e = if code < 0x80 { self.direct_ea(b, i) } else { self.absolute(b, i, true) };
                self.store(b, e, 0, m);
            }

            // Modifications en mémoire.
            0x04 | 0x0C | 0x14 | 0x1C => {
                let e = if code & 8 == 0 { self.direct_ea(b, Index::No) } else { self.absolute(b, Index::No, true) };
                self.modify(b, e, if code & 0x10 == 0 { Mod::Tsb } else { Mod::Trb }, m);
            }
            _ if code & 7 == 6 => {
                let i = if code & 0x10 != 0 { Index::X } else { Index::No };
                let e = if code & 8 == 0 { self.direct_ea(b, i) } else { self.absolute(b, i, true) };
                self.modify(b, e, MODIFY[code as usize >> 5], m);
            }
            0x0A | 0x1A | 0x2A | 0x3A | 0x4A | 0x6A => {
                self.idle_irq(b);
                let op = match code { 0x0A => Mod::Asl, 0x1A => Mod::Inc, 0x2A => Mod::Rol, 0x3A => Mod::Dec, 0x4A => Mod::Lsr, _ => Mod::Ror };
                let v = self.change(op, self.a, m);
                self.a = if m { v } else { self.a & 0xFF00 | v };
            }
            0x88 | 0xC8 | 0xCA | 0xE8 => {
                self.idle_irq(b);
                let op = if matches!(code, 0x88 | 0xCA) { Mod::Dec } else { Mod::Inc };
                if matches!(code, 0x88 | 0xC8) {
                    self.y = self.change(op, self.y, x);
                } else {
                    self.x = self.change(op, self.x, x);
                }
            }

            // Sauts.
            0x10 => self.branch(b, !self.is(N)),
            0x30 => self.branch(b, self.is(N)),
            0x50 => self.branch(b, !self.is(V)),
            0x70 => self.branch(b, self.is(V)),
            0x80 => self.branch(b, true),
            0x90 => self.branch(b, !self.is(C)),
            0xB0 => self.branch(b, self.is(C)),
            0xD0 => self.branch(b, !self.is(Z)),
            0xF0 => self.branch(b, self.is(Z)),
            0x82 => {
                let u = self.fetch16(b);
                b.last(self.p);
                b.idle();
                self.pc = self.pc.wrapping_add(u);
                b.branched();
            }
            0x4C => {
                let to = self.immediate(b, true);
                self.near(b, to);
            }
            0x5C => {
                let low = self.fetch16(b) as u32;
                b.last(self.p);
                let to = low | (self.fetch(b) as u32) << 16;
                self.jump(b, to);
            }
            0x6C => {
                let v = self.fetch16(b);
                let to = self.load(b, Ea(v as u32, BANK), true);
                self.near(b, to);
            }
            0x7C => {
                let v = self.fetch16(b);
                b.idle();
                let to = self.load(b, Ea((self.pb as u32) << 16 | v.wrapping_add(self.x) as u32, BANK), true);
                self.near(b, to);
            }
            0xDC => {
                let e = Ea(self.fetch16(b) as u32, BANK);
                let low = Self::word(b, e) as u32;
                b.last(self.p);
                let to = low | (b.read(e.at(2)) as u32) << 16;
                self.jump(b, to);
            }
            0x20 => {
                let to = self.fetch16(b);
                b.idle();
                self.pc = self.pc.wrapping_sub(1);
                self.push(b, (self.pc >> 8) as u8);
                b.last(self.p);
                self.push(b, self.pc as u8);
                self.near(b, to);
            }
            0x22 => {
                let low = self.fetch16(b) as u32;
                self.push_free(b, self.pb);
                b.idle();
                let to = low | (self.fetch(b) as u32) << 16;
                self.push_free16(b, self.pc.wrapping_sub(1));
                self.jump(b, to);
            }
            0xFC => {
                let low = self.fetch(b);
                self.push_free(b, (self.pc >> 8) as u8);
                self.push_free(b, self.pc as u8);
                let v = u16::from_le_bytes([low, self.fetch(b)]);
                b.idle();
                let to = self.load(b, Ea((self.pb as u32) << 16 | v.wrapping_add(self.x) as u32, BANK), true);
                self.stack_page();
                self.near(b, to);
            }
            0x40 => {
                b.idle();
                b.idle();
                let p = self.pull(b);
                self.set_p(p);
                let low = self.pull(b);
                if self.e {
                    b.last(self.p);
                    self.pc = u16::from_le_bytes([low, self.pull(b)]);
                } else {
                    self.pc = u16::from_le_bytes([low, self.pull(b)]);
                    b.last(self.p);
                    self.pb = self.pull(b);
                }
                b.jumped();
            }
            0x60 => {
                b.idle();
                b.idle();
                let to = u16::from_le_bytes([self.pull(b), self.pull(b)]);
                b.last(self.p);
                b.idle();
                self.near(b, to.wrapping_add(1));
            }
            0x6B => {
                b.idle();
                b.idle();
                let to = u16::from_le_bytes([self.pull_free(b), self.pull_free(b)]);
                b.last(self.p);
                self.pb = self.pull_free(b);
                self.stack_page();
                self.near(b, to.wrapping_add(1));
            }
            0x00 | 0x02 => {
                self.fetch(b);
                let v = match (code, self.e) { (0, true) => 0xFFFE, (0, _) => 0xFFE6, (_, true) => 0xFFF4, _ => 0xFFE4 };
                self.vector(b, v, self.p);
            }

            // Pile.
            0x08 => self.push_reg(b, self.p as u16, false),
            0x4B => self.push_reg(b, self.pb as u16, false),
            0x8B => self.push_reg(b, self.b as u16, false),
            0x48 => self.push_reg(b, self.a, m),
            0x5A => self.push_reg(b, self.y, x),
            0xDA => self.push_reg(b, self.x, x),
            0x68 => {
                let v = self.pull_reg(b, m);
                self.a = if m { v } else { self.a & 0xFF00 | v };
            }
            0x7A => self.y = self.pull_reg(b, x),
            0xFA => self.x = self.pull_reg(b, x),
            0x0B => {
                b.idle();
                self.push_free16(b, self.d);
            }
            0x2B => {
                b.idle();
                b.idle();
                let low = self.pull_free(b);
                b.last(self.p);
                self.d = u16::from_le_bytes([low, self.pull_free(b)]);
                self.nz(self.d, true);
                self.stack_page();
            }
            0xAB => {
                b.idle();
                b.idle();
                b.last(self.p);
                self.b = self.pull_free(b);
                self.nz(self.b as u16, false);
                self.stack_page();
            }
            0x28 => {
                b.idle();
                b.idle();
                b.last(self.p);
                let p = self.pull(b);
                self.set_p(p);
            }
            0xF4 => {
                let v = self.fetch16(b);
                self.push_free16(b, v);
            }
            0xD4 => {
                let u = self.direct(b);
                let v = Self::word(b, Ea(self.d.wrapping_add(u) as u32, BANK));
                self.push_free16(b, v);
            }
            0x62 => {
                let v = self.fetch16(b);
                b.idle();
                self.push_free16(b, self.pc.wrapping_add(v));
            }

            // Copies entre registres.
            0x1B => {
                self.idle_irq(b);
                self.s = self.a;
                self.stack_page();
            }
            0x3B => self.a = self.transfer(b, self.s, true),
            0x5B => self.d = self.transfer(b, self.a, true),
            0x7B => self.a = self.transfer(b, self.d, true),
            0x8A | 0x98 => {
                let v = self.transfer(b, if code == 0x8A { self.x } else { self.y }, m);
                self.a = if m { v } else { self.a & 0xFF00 | v & 0xFF };
            }
            0x9A => {
                self.idle_irq(b);
                self.s = self.x;
                self.stack_page();
            }
            0x9B | 0xA8 | 0xAA | 0xBA | 0xBB => {
                let v = match code { 0x9B => self.x, 0xBA => self.s, 0xBB => self.y, _ => self.a };
                let v = self.transfer(b, v, x) & if x { 0xFFFF } else { 0xFF };
                if matches!(code, 0x9B | 0xA8) { self.y = v } else { self.x = v }
            }
            0xEB => {
                b.idle();
                b.last(self.p);
                b.idle();
                self.a = self.a.swap_bytes();
                self.nz(self.a, false);
            }

            // Indicateurs.
            0x18 | 0x38 | 0x58 | 0x78 | 0xB8 | 0xD8 | 0xF8 => {
                self.idle_irq(b);
                let f = match code >> 5 { 0 | 1 => C, 2 | 3 => I, 5 => V, _ => D };
                self.flag(f, code & 0x20 != 0 && code != 0xB8);
            }
            0xC2 | 0xE2 => {
                let w = self.fetch(b);
                b.last(self.p);
                b.idle();
                self.set_p(if code == 0xC2 { self.p & !w } else { self.p | w });
            }
            0xFB => {
                self.idle_irq(b);
                let c = self.is(C);
                self.flag(C, self.e);
                self.e = c;
                if self.e {
                    self.set_p(self.p);
                    self.stack_page();
                }
            }

            0x44 | 0x54 => {
                self.b = self.fetch(b);
                let from = self.fetch(b) as u32;
                let v = b.read(from << 16 | self.x as u32);
                b.write((self.b as u32) << 16 | self.y as u32, v);
                b.idle();
                let step = if code == 0x54 { 1 } else { 0xFFFF };
                let mask = if x { 0xFFFF } else { 0xFF };
                self.x = self.x.wrapping_add(step) & mask;
                self.y = self.y.wrapping_add(step) & mask;
                b.last(self.p);
                b.idle();
                self.a = self.a.wrapping_sub(1);
                if self.a != 0xFFFF {
                    self.pc = self.pc.wrapping_sub(3);
                }
            }
            0x42 => {
                b.last(self.p);
                self.fetch(b);
            }
            0xCB => self.waiting = true,
            0xDB => self.stopped = true,
            _ => self.idle_irq(b),
        }
    }
}
