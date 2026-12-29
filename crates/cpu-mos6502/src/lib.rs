//! Processeur MOS 6502, dans sa version sans mode décimal (Ricoh 2A03).
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

/// Chaque accès dure un cycle : le bus fait avancer le reste de la console.
pub trait Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, v: u8);
    /// Ligne d'interruption masquable.
    fn irq(&self) -> bool;
    /// Interruption non masquable en attente.
    fn nmi(&self) -> bool;
    fn take_nmi(&mut self);
}

#[derive(Clone, Copy, PartialEq)]
enum Kind { Own, Load, Store, Modify }
#[derive(Clone, Copy)]
enum Mode { Abs, Jmp, Abx, Abxw, Aby, Abyw, Imm, Imp, Ind, Izx, Izy, Izyw, Zp, Zpx, Zpy }
#[derive(Clone, Copy)]
enum Op {
    Aac, Aax, Adc, And, Ane, Arr, Asla, Aslm, Asr, Atx, Axs, Bcc, Bcs, Beq, Bit, Bmi, Bne, Bpl, Brk,
    Bvc, Bvs, Clc, Cld, Cli, Clv, Cmp, Cpx, Cpy, Dcp, Dec, Dex, Dey, Eor, Inc, Inx, Iny, Isc, Jam,
    Jmp_, Jsr, Las, Lax, Lda, Ldx, Ldy, Lsra, Lsrm, Nop, Ora, Pha, Php, Pla, Plp, Rla, Rola, Rolm,
    Rora, Rorm, Rra, Rti, Rts, Sbc, Sec, Sed, Sei, Slo, Sre, Sta, Stx, Sty, Sxa, Sya, Tas, Tax, Tay,
    Tsx, Txa, Txs, Tya,
}
use Kind::*;
use Mode::*;
use Op::*;

static TABLE: [(Kind, Mode, Op); 256] = [
    (Own, Imp, Brk), (Load, Izx, Ora), (Own, Imp, Jam), (Modify, Izx, Slo),
    (Load, Zp, Nop), (Load, Zp, Ora), (Modify, Zp, Aslm), (Modify, Zp, Slo),
    (Own, Imp, Php), (Load, Imm, Ora), (Load, Imp, Asla), (Load, Imm, Aac),
    (Load, Abs, Nop), (Load, Abs, Ora), (Modify, Abs, Aslm), (Modify, Abs, Slo),
    (Own, Imm, Bpl), (Load, Izy, Ora), (Own, Imp, Jam), (Modify, Izyw, Slo),
    (Load, Zpx, Nop), (Load, Zpx, Ora), (Modify, Zpx, Aslm), (Modify, Zpx, Slo),
    (Load, Imp, Clc), (Load, Aby, Ora), (Load, Imp, Nop), (Modify, Abyw, Slo),
    (Load, Abx, Nop), (Load, Abx, Ora), (Modify, Abxw, Aslm), (Modify, Abxw, Slo),
    (Own, Imp, Jsr), (Load, Izx, And), (Own, Imp, Jam), (Modify, Izx, Rla),
    (Load, Zp, Bit), (Load, Zp, And), (Modify, Zp, Rolm), (Modify, Zp, Rla),
    (Own, Imp, Plp), (Load, Imm, And), (Load, Imp, Rola), (Load, Imm, Aac),
    (Load, Abs, Bit), (Load, Abs, And), (Modify, Abs, Rolm), (Modify, Abs, Rla),
    (Own, Imm, Bmi), (Load, Izy, And), (Own, Imp, Jam), (Modify, Izyw, Rla),
    (Load, Zpx, Nop), (Load, Zpx, And), (Modify, Zpx, Rolm), (Modify, Zpx, Rla),
    (Load, Imp, Sec), (Load, Aby, And), (Load, Imp, Nop), (Modify, Abyw, Rla),
    (Load, Abx, Nop), (Load, Abx, And), (Modify, Abxw, Rolm), (Modify, Abxw, Rla),
    (Own, Imp, Rti), (Load, Izx, Eor), (Own, Imp, Jam), (Modify, Izx, Sre),
    (Load, Zp, Nop), (Load, Zp, Eor), (Modify, Zp, Lsrm), (Modify, Zp, Sre),
    (Own, Imp, Pha), (Load, Imm, Eor), (Load, Imp, Lsra), (Load, Imm, Asr),
    (Own, Jmp, Jmp_), (Load, Abs, Eor), (Modify, Abs, Lsrm), (Modify, Abs, Sre),
    (Own, Imm, Bvc), (Load, Izy, Eor), (Own, Imp, Jam), (Modify, Izyw, Sre),
    (Load, Zpx, Nop), (Load, Zpx, Eor), (Modify, Zpx, Lsrm), (Modify, Zpx, Sre),
    (Load, Imp, Cli), (Load, Aby, Eor), (Load, Imp, Nop), (Modify, Abyw, Sre),
    (Load, Abx, Nop), (Load, Abx, Eor), (Modify, Abxw, Lsrm), (Modify, Abxw, Sre),
    (Own, Imp, Rts), (Load, Izx, Adc), (Own, Imp, Jam), (Modify, Izx, Rra),
    (Load, Zp, Nop), (Load, Zp, Adc), (Modify, Zp, Rorm), (Modify, Zp, Rra),
    (Own, Imp, Pla), (Load, Imm, Adc), (Load, Imp, Rora), (Load, Imm, Arr),
    (Own, Ind, Jmp_), (Load, Abs, Adc), (Modify, Abs, Rorm), (Modify, Abs, Rra),
    (Own, Imm, Bvs), (Load, Izy, Adc), (Own, Imp, Jam), (Modify, Izyw, Rra),
    (Load, Zpx, Nop), (Load, Zpx, Adc), (Modify, Zpx, Rorm), (Modify, Zpx, Rra),
    (Load, Imp, Sei), (Load, Aby, Adc), (Load, Imp, Nop), (Modify, Abyw, Rra),
    (Load, Abx, Nop), (Load, Abx, Adc), (Modify, Abxw, Rorm), (Modify, Abxw, Rra),
    (Load, Imm, Nop), (Store, Izx, Sta), (Load, Imm, Nop), (Store, Izx, Aax),
    (Store, Zp, Sty), (Store, Zp, Sta), (Store, Zp, Stx), (Store, Zp, Aax),
    (Load, Imp, Dey), (Load, Imm, Nop), (Load, Imp, Txa), (Load, Imm, Ane),
    (Store, Abs, Sty), (Store, Abs, Sta), (Store, Abs, Stx), (Store, Abs, Aax),
    (Own, Imm, Bcc), (Store, Izyw, Sta), (Own, Imp, Jam), (Store, Izyw, Aax),
    (Store, Zpx, Sty), (Store, Zpx, Sta), (Store, Zpy, Stx), (Store, Zpy, Aax),
    (Load, Imp, Tya), (Store, Abyw, Sta), (Load, Imp, Txs), (Store, Abyw, Tas),
    (Store, Abxw, Sya), (Store, Abxw, Sta), (Store, Abyw, Sxa), (Store, Abyw, Aax),
    (Load, Imm, Ldy), (Load, Izx, Lda), (Load, Imm, Ldx), (Load, Izx, Lax),
    (Load, Zp, Ldy), (Load, Zp, Lda), (Load, Zp, Ldx), (Load, Zp, Lax),
    (Load, Imp, Tay), (Load, Imm, Lda), (Load, Imp, Tax), (Load, Imm, Atx),
    (Load, Abs, Ldy), (Load, Abs, Lda), (Load, Abs, Ldx), (Load, Abs, Lax),
    (Own, Imm, Bcs), (Load, Izy, Lda), (Own, Imp, Jam), (Load, Izy, Lax),
    (Load, Zpx, Ldy), (Load, Zpx, Lda), (Load, Zpy, Ldx), (Load, Zpy, Lax),
    (Load, Imp, Clv), (Load, Aby, Lda), (Load, Imp, Tsx), (Load, Aby, Las),
    (Load, Abx, Ldy), (Load, Abx, Lda), (Load, Aby, Ldx), (Load, Aby, Lax),
    (Load, Imm, Cpy), (Load, Izx, Cmp), (Load, Imm, Nop), (Modify, Izx, Dcp),
    (Load, Zp, Cpy), (Load, Zp, Cmp), (Modify, Zp, Dec), (Modify, Zp, Dcp),
    (Load, Imp, Iny), (Load, Imm, Cmp), (Load, Imp, Dex), (Load, Imm, Axs),
    (Load, Abs, Cpy), (Load, Abs, Cmp), (Modify, Abs, Dec), (Modify, Abs, Dcp),
    (Own, Imm, Bne), (Load, Izy, Cmp), (Own, Imp, Jam), (Modify, Izyw, Dcp),
    (Load, Zpx, Nop), (Load, Zpx, Cmp), (Modify, Zpx, Dec), (Modify, Zpx, Dcp),
    (Load, Imp, Cld), (Load, Aby, Cmp), (Load, Imp, Nop), (Modify, Abyw, Dcp),
    (Load, Abx, Nop), (Load, Abx, Cmp), (Modify, Abxw, Dec), (Modify, Abxw, Dcp),
    (Load, Imm, Cpx), (Load, Izx, Sbc), (Load, Imm, Nop), (Modify, Izx, Isc),
    (Load, Zp, Cpx), (Load, Zp, Sbc), (Modify, Zp, Inc), (Modify, Zp, Isc),
    (Load, Imp, Inx), (Load, Imm, Sbc), (Load, Imp, Nop), (Load, Imm, Sbc),
    (Load, Abs, Cpx), (Load, Abs, Sbc), (Modify, Abs, Inc), (Modify, Abs, Isc),
    (Own, Imm, Beq), (Load, Izy, Sbc), (Own, Imp, Jam), (Modify, Izyw, Isc),
    (Load, Zpx, Nop), (Load, Zpx, Sbc), (Modify, Zpx, Inc), (Modify, Zpx, Isc),
    (Load, Imp, Sed), (Load, Aby, Sbc), (Load, Imp, Nop), (Modify, Abyw, Isc),
    (Load, Abx, Nop), (Load, Abx, Sbc), (Modify, Abxw, Inc), (Modify, Abxw, Isc),
];

const C: u8 = 1;
const Z: u8 = 2;
const I: u8 = 4;
const D: u8 = 8;
const V: u8 = 64;
const N: u8 = 128;

#[derive(Default)]
pub struct Mos6502 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    mar: u16,
    mdr: u8,
    /// Une interruption passera avant la prochaine instruction.
    pending: bool,
}
persist!(Mos6502 { a, x, y, s, p, pc, mar, mdr, pending });

impl Mos6502 {
    fn flag(&mut self, f: u8, on: bool) {
        self.p = if on { self.p | f } else { self.p & !f };
    }
    fn nz(&mut self, v: u8) -> u8 {
        self.p = self.p & !(N | Z) | v & N | if v == 0 { Z } else { 0 };
        v
    }
    fn irq(&self, b: &impl Bus) -> bool {
        b.irq() && self.p & I == 0
    }
    /// Les interruptions sont relevées juste avant le dernier cycle.
    fn last(&mut self, b: &impl Bus) {
        self.pending = self.irq(b) || b.nmi();
    }

    fn operand(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn word(&mut self, b: &mut impl Bus) -> u16 {
        let low = self.operand(b);
        u16::from_le_bytes([low, self.operand(b)])
    }
    fn pointer(&mut self, b: &mut impl Bus, zp: u8) -> u16 {
        let low = b.read(zp as u16);
        u16::from_le_bytes([low, b.read(zp.wrapping_add(1) as u16)])
    }
    fn push(&mut self, b: &mut impl Bus, v: u8) {
        b.write(0x100 | self.s as u16, v);
        self.s = self.s.wrapping_sub(1);
    }
    fn pull(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        b.read(0x100 | self.s as u16)
    }
    /// Accès perdu à la mauvaise page, le temps d'ajouter la retenue.
    fn indexed(&mut self, b: &mut impl Bus, base: u16, index: u8, always: bool) -> u16 {
        let to = base.wrapping_add(index as u16);
        if always || to >> 8 != base >> 8 {
            b.read(base & 0xFF00 | to & 0xFF);
        }
        to
    }

    fn address(&mut self, b: &mut impl Bus, m: Mode) -> u16 {
        match m {
            Imp => self.pc,
            Imm => {
                self.pc = self.pc.wrapping_add(1);
                self.pc.wrapping_sub(1)
            }
            Zp => self.operand(b) as u16,
            Zpx | Zpy => {
                let zp = self.operand(b);
                b.read(zp as u16);
                zp.wrapping_add(if matches!(m, Zpx) { self.x } else { self.y }) as u16
            }
            Abs => self.word(b),
            Jmp => {
                let low = self.operand(b);
                self.last(b);
                u16::from_le_bytes([low, self.operand(b)])
            }
            Abx | Abxw | Aby | Abyw => {
                let base = self.word(b);
                let index = if matches!(m, Abx | Abxw) { self.x } else { self.y };
                self.indexed(b, base, index, matches!(m, Abxw | Abyw))
            }
            Ind => {
                let at = self.word(b);
                let low = b.read(at);
                self.last(b);
                // Le poids fort est lu dans la même page.
                u16::from_le_bytes([low, b.read(at & 0xFF00 | at.wrapping_add(1) & 0xFF)])
            }
            Izx => {
                let zp = self.operand(b);
                b.read(zp as u16);
                self.pointer(b, zp.wrapping_add(self.x))
            }
            Izy | Izyw => {
                let zp = self.operand(b);
                let base = self.pointer(b, zp);
                self.indexed(b, base, self.y, matches!(m, Izyw))
            }
        }
    }

    pub fn power(&mut self) {
        *self = Self { p: I, ..Self::default() };
    }

    pub fn reset(&mut self, b: &mut impl Bus) {
        b.read(self.pc);
        b.read(self.pc);
        for _ in 0..3 {
            b.read(0x100 | self.s as u16);
            self.s = self.s.wrapping_sub(1);
        }
        self.p |= I;
        let low = b.read(0xFFFC);
        self.last(b);
        self.pc = u16::from_le_bytes([low, b.read(0xFFFD)]);
    }

    /// Une interruption non masquable qui survient à temps détourne l'autre.
    fn vector(&mut self, b: &mut impl Bus) -> u16 {
        if !b.nmi() {
            return 0xFFFE;
        }
        b.take_nmi();
        0xFFFA
    }

    fn interrupt(&mut self, b: &mut impl Bus) {
        b.read(self.pc);
        b.read(self.pc);
        self.push(b, (self.pc >> 8) as u8);
        self.push(b, self.pc as u8);
        let v = self.vector(b);
        self.push(b, self.p | 0x20);
        self.p |= I;
        let low = b.read(v);
        self.last(b);
        self.pc = u16::from_le_bytes([low, b.read(v + 1)]);
    }

    /// Une instruction, ou une interruption puis une instruction.
    pub fn step(&mut self, b: &mut impl Bus) {
        if self.pending {
            self.interrupt(b);
        }
        let code = self.operand(b);
        let (kind, mode, op) = TABLE[code as usize];
        self.mar = self.address(b, mode);
        match kind {
            Own => self.own(b, op),
            Load => {
                self.last(b);
                self.mdr = b.read(self.mar);
                self.run(op);
            }
            Store => {
                self.run(op);
                self.last(b);
                b.write(self.mar, self.mdr);
            }
            Modify => {
                self.mdr = b.read(self.mar);
                b.write(self.mar, self.mdr);
                self.run(op);
                self.last(b);
                b.write(self.mar, self.mdr);
            }
        }
    }

    fn branch(&mut self, b: &mut impl Bus, take: bool) {
        if !take {
            self.last(b);
            self.mdr = b.read(self.mar);
            return;
        }
        let irq = self.irq(b);
        self.mdr = b.read(self.mar);
        let to = self.pc.wrapping_add(self.mdr as i8 as u16);
        let wrong = self.pc & 0xFF00 | to & 0xFF;
        if wrong != to {
            b.read(self.pc);
            self.last(b);
            b.read(wrong);
        } else {
            // Une interruption arrivée trop tard attend l'instruction suivante.
            if irq { self.last(b) } else { self.pending = b.nmi() }
            b.read(self.pc);
        }
        self.pc = to;
    }

    /// Instructions qui règlent elles-mêmes leurs cycles.
    fn own(&mut self, b: &mut impl Bus, op: Op) {
        let p = self.p;
        match op {
            Bcc => self.branch(b, p & C == 0),
            Bcs => self.branch(b, p & C != 0),
            Bne => self.branch(b, p & Z == 0),
            Beq => self.branch(b, p & Z != 0),
            Bpl => self.branch(b, p & N == 0),
            Bmi => self.branch(b, p & N != 0),
            Bvc => self.branch(b, p & V == 0),
            Bvs => self.branch(b, p & V != 0),
            Jmp_ => self.pc = self.mar,
            Brk => {
                b.read(self.mar);
                self.pc = self.pc.wrapping_add(1);
                self.push(b, (self.pc >> 8) as u8);
                self.push(b, self.pc as u8);
                let v = self.vector(b);
                self.push(b, self.p | 0x30);
                self.p |= I;
                let low = b.read(v);
                self.pending = self.irq(b);
                self.pc = u16::from_le_bytes([low, b.read(v + 1)]);
            }
            Jsr => {
                let low = self.operand(b);
                b.read(0x100 | self.s as u16);
                self.push(b, (self.pc >> 8) as u8);
                self.push(b, self.pc as u8);
                self.last(b);
                self.pc = u16::from_le_bytes([low, self.operand(b)]);
            }
            Pha | Php => {
                b.read(self.mar);
                self.last(b);
                let v = if matches!(op, Pha) { self.a } else { self.p | 0x30 };
                self.push(b, v);
            }
            Pla | Plp => {
                b.read(self.mar);
                b.read(0x100 | self.s as u16);
                self.last(b);
                let v = self.pull(b);
                if matches!(op, Pla) { self.a = self.nz(v) } else { self.p = v & 0xCF }
            }
            Rti | Rts => {
                b.read(self.mar);
                b.read(0x100 | self.s as u16);
                if matches!(op, Rti) {
                    self.p = self.pull(b) & 0xCF;
                }
                let low = self.pull(b);
                if matches!(op, Rti) {
                    self.last(b);
                }
                self.pc = u16::from_le_bytes([low, self.pull(b)]);
                if matches!(op, Rts) {
                    self.last(b);
                    b.read(self.pc);
                    self.pc = self.pc.wrapping_add(1);
                }
            }
            // Le processeur se fige.
            _ => {
                b.read(self.pc);
                self.pc = self.pc.wrapping_sub(1);
            }
        }
    }

    fn adc(&mut self, v: u8) {
        let o = self.a as u16 + v as u16 + (self.p & C) as u16;
        self.flag(C, o > 0xFF);
        let r = o as u8;
        self.flag(V, !(self.a ^ v) & (self.a ^ r) & 0x80 != 0);
        self.a = self.nz(r);
    }
    fn compare(&mut self, r: u8) {
        self.flag(C, r >= self.mdr);
        self.nz(r.wrapping_sub(self.mdr));
    }
    fn asl(&mut self, v: u8) -> u8 {
        self.flag(C, v & 0x80 != 0);
        self.nz(v << 1)
    }
    fn lsr(&mut self, v: u8) -> u8 {
        self.flag(C, v & 1 != 0);
        self.nz(v >> 1)
    }
    fn rol(&mut self, v: u8) -> u8 {
        let c = self.p & C;
        self.flag(C, v & 0x80 != 0);
        self.nz(v << 1 | c)
    }
    fn ror(&mut self, v: u8) -> u8 {
        let c = self.p & C;
        self.flag(C, v & 1 != 0);
        self.nz(v >> 1 | c << 7)
    }

    /// Calcul d'une instruction dont la valeur est déjà lue, ou pas encore écrite.
    fn run(&mut self, op: Op) {
        let v = self.mdr;
        match op {
            Nop => {}
            Lda => self.a = self.nz(v),
            Ldx => self.x = self.nz(v),
            Ldy => self.y = self.nz(v),
            Lax => {
                self.a = self.nz(v);
                self.x = v;
            }
            Sta => self.mdr = self.a,
            Stx => self.mdr = self.x,
            Sty => self.mdr = self.y,
            Aax => self.mdr = self.a & self.x,
            Tax => self.x = self.nz(self.a),
            Tay => self.y = self.nz(self.a),
            Tsx => self.x = self.nz(self.s),
            Txa => self.a = self.nz(self.x),
            Tya => self.a = self.nz(self.y),
            Txs => self.s = self.x,
            Inx => self.x = self.nz(self.x.wrapping_add(1)),
            Iny => self.y = self.nz(self.y.wrapping_add(1)),
            Dex => self.x = self.nz(self.x.wrapping_sub(1)),
            Dey => self.y = self.nz(self.y.wrapping_sub(1)),
            Inc => self.mdr = self.nz(v.wrapping_add(1)),
            Dec => self.mdr = self.nz(v.wrapping_sub(1)),
            Adc => self.adc(v),
            Sbc => self.adc(!v),
            And => self.a = self.nz(self.a & v),
            Ora => self.a = self.nz(self.a | v),
            Eor => self.a = self.nz(self.a ^ v),
            Cmp => self.compare(self.a),
            Cpx => self.compare(self.x),
            Cpy => self.compare(self.y),
            Bit => {
                self.flag(Z, self.a & v == 0);
                self.p = self.p & !(N | V) | v & (N | V);
            }
            Clc => self.p &= !C,
            Sec => self.p |= C,
            Cli => self.p &= !I,
            Sei => self.p |= I,
            Cld => self.p &= !D,
            Sed => self.p |= D,
            Clv => self.p &= !V,
            Asla => self.a = self.asl(self.a),
            Lsra => self.a = self.lsr(self.a),
            Rola => self.a = self.rol(self.a),
            Rora => self.a = self.ror(self.a),
            Aslm => self.mdr = self.asl(v),
            Lsrm => self.mdr = self.lsr(v),
            Rolm => self.mdr = self.rol(v),
            Rorm => self.mdr = self.ror(v),
            // Instructions non documentées.
            Slo => {
                self.mdr = self.asl(v);
                self.a = self.nz(self.a | self.mdr);
            }
            Sre => {
                self.mdr = self.lsr(v);
                self.a = self.nz(self.a ^ self.mdr);
            }
            Rla => {
                self.mdr = self.rol(v);
                self.a = self.nz(self.a & self.mdr);
            }
            Rra => {
                self.mdr = self.ror(v);
                self.adc(self.mdr);
            }
            Dcp => {
                self.mdr = v.wrapping_sub(1);
                self.compare(self.a);
            }
            Isc => {
                self.mdr = v.wrapping_add(1);
                self.adc(!self.mdr);
            }
            Aac => {
                self.a = self.nz(self.a & v);
                self.flag(C, self.a & 0x80 != 0);
            }
            Asr => self.a = self.lsr(self.a & v),
            Arr => {
                self.a = self.nz((self.a & v) >> 1 | (self.p & C) << 7);
                self.flag(C, self.a & 0x40 != 0);
                self.flag(V, (self.a >> 6 ^ self.a >> 5) & 1 != 0);
            }
            Axs => {
                let r = self.a & self.x;
                self.compare(r);
                self.x = r.wrapping_sub(v);
            }
            // Ces deux-là dépendent de la température de la puce.
            Ane => self.a = self.nz((self.a | 0xEE) & self.x & v),
            Atx => {
                self.a = self.nz((self.a | 0xEE) & v);
                self.x = self.a;
            }
            Las => {
                self.s &= v;
                self.a = self.nz(self.s);
                self.x = self.s;
            }
            // Le poids fort de l'adresse se mêle à la valeur, et la remplace si la page change.
            Sxa | Sya | Tas => {
                let (value, index) = match op {
                    Sxa => (self.x, self.y),
                    Sya => (self.y, self.x),
                    _ => (self.a & self.x, self.y),
                };
                if matches!(op, Tas) {
                    self.s = value;
                }
                let base = (self.mar.wrapping_sub(index as u16) >> 8) as u8;
                self.mdr = value & base.wrapping_add(1);
                if base != (self.mar >> 8) as u8 {
                    self.mar = (self.mdr as u16) << 8 | self.mar & 0xFF;
                }
            }
            _ => unreachable!(),
        }
    }
}
