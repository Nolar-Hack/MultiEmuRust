//! Processeur Zilog Z80 (NMOS), cadencé par le bus.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub trait Bus {
    /// Fait avancer la console de `clocks` cycles, avant l'accès qui suit.
    fn step(&mut self, clocks: u32);
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, v: u8);
    fn input(&mut self, port: u16) -> u8;
    fn output(&mut self, port: u16, v: u8);
}

const CF: u8 = 0x01;
const NF: u8 = 0x02;
const PF: u8 = 0x04;
const XF: u8 = 0x08;
const HF: u8 = 0x10;
const YF: u8 = 0x20;
const ZF: u8 = 0x40;
const SF: u8 = 0x80;

const B: usize = 0;
const C: usize = 1;
const H: usize = 4;
const L: usize = 5;
const F: usize = 6;
const A: usize = 7;

pub struct Z80 {
    /// B C D E H L F A : l'ordre des codes d'opération, F à la place de (HL).
    pub r: [u8; 8],
    alt: [u8; 8],
    ix: [u16; 2],
    pub sp: u16,
    pub pc: u16,
    wz: u16,
    i: u8,
    refresh: u8,
    im: u8,
    iff1: bool,
    iff2: bool,
    pub halted: bool,
    /// `ei` vient d'être exécuté : pas d'interruption avant la suivante.
    ei: bool,
    /// `ld a,i` ou `ld a,r` vient d'être exécuté.
    ld_air: bool,
    /// La dernière instruction a modifié les drapeaux (visible par scf et ccf).
    q: bool,
    /// 0 : HL, 1 : IX, 2 : IY.
    prefix: u8,
}
persist!(Z80 { r, alt, ix, sp, pc, wz, i, refresh, im, iff1, iff2, halted, ei, ld_air, q, prefix });

fn parity(v: u8) -> bool {
    v.count_ones() % 2 == 0
}
/// Signe, zéro et copies des bits 3 et 5.
fn szxy(v: u8) -> u8 {
    v & (SF | YF | XF) | if v == 0 { ZF } else { 0 }
}
fn flag(on: bool, f: u8) -> u8 {
    if on { f } else { 0 }
}

impl Default for Z80 {
    fn default() -> Self {
        Self::new()
    }
}

impl Z80 {
    pub fn new() -> Self {
        let mut r = [0; 8];
        (r[A], r[F]) = (0xFF, 0xFF);
        Self {
            r, alt: [0; 8], ix: [0; 2], sp: 0xFFFF, pc: 0, wz: 0, i: 0, refresh: 0, im: 0, iff1: false,
            iff2: false, halted: false, ei: false, ld_air: false, q: false, prefix: 0,
        }
    }

    /// Broche RESET : la plupart des registres survivent.
    pub fn reset(&mut self) {
        (self.pc, self.wz, self.i, self.refresh, self.im, self.prefix) = (0, 0, 0, 0, 0, 0);
        (self.iff1, self.iff2, self.halted, self.ei) = (false, false, false, false);
    }

    /// Interruption masquable. `data` est l'octet présent sur le bus.
    pub fn irq(&mut self, bus: &mut impl Bus, data: u8) -> bool {
        if !self.iff1 || self.ei {
            return false;
        }
        self.bump();
        if self.im == 2 {
            let a = (self.i as u16) << 8 | data as u16;
            self.wz = self.read16(bus, a);
            bus.step(7);
            self.push(bus, self.pc);
            self.pc = self.wz;
        } else {
            bus.step(6);
            self.main(bus, if self.im == 1 { 0xFF } else { data });
        }
        self.iff2 = false;
        self.accepted();
        true
    }

    pub fn nmi(&mut self, bus: &mut impl Bus) {
        self.bump();
        self.push(bus, self.pc);
        bus.step(5);
        (self.wz, self.pc) = (0x66, 0x66);
        self.accepted();
    }

    fn accepted(&mut self) {
        (self.iff1, self.halted) = (false, false);
        if self.ld_air {
            self.r[F] &= !PF;
        }
        (self.ld_air, self.q) = (false, false);
    }

    pub fn step(&mut self, bus: &mut impl Bus) {
        (self.ei, self.ld_air) = (false, false);
        if self.halted {
            return bus.step(1);
        }
        let mut op;
        loop {
            self.bump();
            op = self.opcode(bus);
            match op {
                0xDD => self.prefix = 1,
                0xFD => self.prefix = 2,
                _ => break,
            }
        }
        match op {
            0xCB if self.prefix != 0 => {
                let d = self.operand(bus) as i8;
                self.wz = self.hl().wrapping_add(d as u16);
                let op = self.operand(bus);
                bus.step(2);
                self.bits(bus, op, Some(self.wz));
            }
            0xCB => {
                self.bump();
                let op = self.opcode(bus);
                self.bits(bus, op, None);
            }
            0xED => {
                self.prefix = 0;
                self.bump();
                let op = self.opcode(bus);
                self.extended(bus, op);
            }
            _ => self.main(bus, op),
        }
        self.prefix = 0;
    }

    fn bump(&mut self) {
        self.refresh = self.refresh & 0x80 | self.refresh.wrapping_add(1) & 0x7F;
    }

    // --- Accès mémoire ---

    fn opcode(&mut self, bus: &mut impl Bus) -> u8 {
        bus.step(4);
        let v = bus.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn operand(&mut self, bus: &mut impl Bus) -> u8 {
        let v = self.read(bus, self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn operand16(&mut self, bus: &mut impl Bus) -> u16 {
        let lo = self.operand(bus) as u16;
        lo | (self.operand(bus) as u16) << 8
    }
    fn read(&mut self, bus: &mut impl Bus, a: u16) -> u8 {
        bus.step(3);
        bus.read(a)
    }
    fn write(&mut self, bus: &mut impl Bus, a: u16, v: u8) {
        bus.step(3);
        bus.write(a, v);
    }
    fn read16(&mut self, bus: &mut impl Bus, a: u16) -> u16 {
        let lo = self.read(bus, a) as u16;
        lo | (self.read(bus, a.wrapping_add(1)) as u16) << 8
    }
    fn input(&mut self, bus: &mut impl Bus, port: u16) -> u8 {
        bus.step(4);
        bus.input(port)
    }
    fn output(&mut self, bus: &mut impl Bus, port: u16, v: u8) {
        bus.step(4);
        bus.output(port, v);
    }
    fn push(&mut self, bus: &mut impl Bus, v: u16) {
        self.sp = self.sp.wrapping_sub(1);
        self.write(bus, self.sp, (v >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        self.write(bus, self.sp, v as u8);
    }
    fn pop(&mut self, bus: &mut impl Bus) -> u16 {
        let v = self.read16(bus, self.sp);
        self.sp = self.sp.wrapping_add(2);
        v
    }

    // --- Registres ---

    fn pair(&self, i: usize) -> u16 {
        u16::from_be_bytes([self.r[i], self.r[i + 1]])
    }
    fn set_pair(&mut self, i: usize, v: u16) {
        [self.r[i], self.r[i + 1]] = v.to_be_bytes();
    }
    fn bc(&self) -> u16 {
        self.pair(B)
    }
    fn hl(&self) -> u16 {
        if self.prefix == 0 { self.pair(H) } else { self.ix[self.prefix as usize - 1] }
    }
    fn set_hl(&mut self, v: u16) {
        if self.prefix == 0 { self.set_pair(H, v) } else { self.ix[self.prefix as usize - 1] = v }
    }
    fn af(&self) -> u16 {
        u16::from_be_bytes([self.r[A], self.r[F]])
    }
    fn rp(&self, p: u8) -> u16 {
        match p {
            0 => self.bc(),
            1 => self.pair(2),
            2 => self.hl(),
            _ => self.sp,
        }
    }
    fn set_rp(&mut self, p: u8, v: u16) {
        match p {
            0 => self.set_pair(B, v),
            1 => self.set_pair(2, v),
            2 => self.set_hl(v),
            _ => self.sp = v,
        }
    }
    /// Registre 8 bits, H et L devenant les moitiés d'IX ou IY sous préfixe.
    fn get(&self, i: u8) -> u8 {
        match (i, self.prefix) {
            (4, 1..) => (self.hl() >> 8) as u8,
            (5, 1..) => self.hl() as u8,
            _ => self.r[i as usize],
        }
    }
    fn set(&mut self, i: u8, v: u8) {
        match (i, self.prefix) {
            (4, 1..) => self.set_hl(self.hl() & 0xFF | (v as u16) << 8),
            (5, 1..) => self.set_hl(self.hl() & 0xFF00 | v as u16),
            _ => self.r[i as usize] = v,
        }
    }
    /// Adresse de l'opérande (HL), (IX+d) ou (IY+d).
    fn addr(&mut self, bus: &mut impl Bus, wait: u32) -> u16 {
        if self.prefix == 0 {
            return self.hl();
        }
        let d = self.operand(bus) as i8;
        bus.step(wait);
        self.wz = self.hl().wrapping_add(d as u16);
        self.wz
    }
    fn cond(&self, y: u8) -> bool {
        let f = [ZF, CF, PF, SF][(y >> 1) as usize];
        (self.r[F] & f != 0) == (y & 1 != 0)
    }
    fn carry(&self) -> u8 {
        self.r[F] & CF
    }

    // --- Calculs ---

    fn add(&mut self, x: u8, y: u8, c: u8) -> u8 {
        let z = x as u16 + y as u16 + c as u16;
        let r = z as u8;
        self.r[F] = szxy(r) | flag(z > 0xFF, CF) | (x ^ y ^ r) & HF | flag(!(x ^ y) & (x ^ r) & 0x80 != 0, PF);
        r
    }
    fn sub(&mut self, x: u8, y: u8, c: u8) -> u8 {
        let z = (x as u16).wrapping_sub(y as u16).wrapping_sub(c as u16);
        let r = z as u8;
        self.r[F] = szxy(r) | NF | flag(z > 0xFF, CF) | (x ^ y ^ r) & HF | flag((x ^ y) & (x ^ r) & 0x80 != 0, PF);
        r
    }
    fn alu(&mut self, op: u8, v: u8) {
        self.q = true;
        let a = self.r[A];
        self.r[A] = match op {
            0 => self.add(a, v, 0),
            1 => self.add(a, v, self.carry()),
            2 => self.sub(a, v, 0),
            3 => self.sub(a, v, self.carry()),
            7 => {
                self.sub(a, v, 0);
                self.r[F] = self.r[F] & !(XF | YF) | v & (XF | YF);
                a
            }
            _ => {
                let r = match op { 4 => a & v, 5 => a ^ v, _ => a | v };
                self.r[F] = szxy(r) | flag(parity(r), PF) | flag(op == 4, HF);
                r
            }
        }
    }
    fn inc(&mut self, v: u8) -> u8 {
        self.q = true;
        let z = v.wrapping_add(1);
        self.r[F] = self.carry() | szxy(z) | flag(z == 0x80, PF) | flag(z & 15 == 0, HF);
        z
    }
    fn dec(&mut self, v: u8) -> u8 {
        self.q = true;
        let z = v.wrapping_sub(1);
        self.r[F] = self.carry() | NF | szxy(z) | flag(z == 0x7F, PF) | flag(z & 15 == 15, HF);
        z
    }
    /// rlc, rrc, rl, rr, sla, sra, sll, srl.
    fn rotate(&mut self, op: u8, v: u8) -> u8 {
        let c = self.carry();
        let (r, out) = match op {
            0 => (v.rotate_left(1), v >> 7),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | c, v >> 7),
            3 => (v >> 1 | c << 7, v & 1),
            4 => (v << 1, v >> 7),
            5 => ((v as i8 >> 1) as u8, v & 1),
            6 => (v << 1 | 1, v >> 7),
            _ => (v >> 1, v & 1),
        };
        self.r[F] = szxy(r) | flag(parity(r), PF) | out;
        r
    }
    fn logic_flags(&mut self, v: u8) {
        self.r[F] = self.carry() | szxy(v) | flag(parity(v), PF);
    }
    fn jump_relative(&mut self, bus: &mut impl Bus, go: bool) {
        self.q = false;
        let d = self.operand(bus) as i8;
        if go {
            bus.step(5);
            self.wz = self.pc.wrapping_add(d as u16);
            self.pc = self.wz;
        }
    }
    fn ret(&mut self, bus: &mut impl Bus) {
        self.wz = self.pop(bus);
        self.pc = self.wz;
    }
    fn call(&mut self, bus: &mut impl Bus, to: u16) {
        bus.step(1);
        self.push(bus, self.pc);
        self.pc = to;
    }

    // --- Instructions ---

    fn main(&mut self, bus: &mut impl Bus, op: u8) {
        let (x, y, z) = (op >> 6, op >> 3 & 7, op & 7);
        let (p, odd) = (y >> 1, y & 1 != 0);
        // Les calculs remettent `q` à vrai ; `scf` et `ccf` ont besoin de l'ancien.
        let q = std::mem::replace(&mut self.q, false);
        match (x, z) {
            (0, 0) => match y {
                0 => {}
                1 => self.r[6..8].swap_with_slice(&mut self.alt[6..8]),
                2 => {
                    bus.step(1);
                    self.r[B] = self.r[B].wrapping_sub(1);
                    self.jump_relative(bus, self.r[B] != 0);
                }
                3 => self.jump_relative(bus, true),
                _ => self.jump_relative(bus, self.cond(y - 4)),
            },
            (0, 1) if !odd => {
                let v = self.operand16(bus);
                self.set_rp(p, v);
            }
            (0, 1) => {
                let (a, b) = (self.hl(), self.rp(p));
                self.wz = a.wrapping_add(1);
                bus.step(7);
                let keep = self.r[F] & (SF | ZF | PF);
                let lo = self.add(a as u8, b as u8, 0);
                let hi = self.add((a >> 8) as u8, (b >> 8) as u8, self.carry());
                self.set_hl(u16::from_be_bytes([hi, lo]));
                self.r[F] = self.r[F] & !(SF | ZF | PF) | keep;
                self.q = true;
            }
            (0, 2) => match y {
                0 | 2 => {
                    let a = self.rp(p);
                    self.write(bus, a, self.r[A]);
                    self.wz = u16::from_be_bytes([self.r[A], (a as u8).wrapping_add(1)]);
                }
                1 | 3 => {
                    let a = self.rp(p);
                    self.r[A] = self.read(bus, a);
                    self.wz = a.wrapping_add(1);
                }
                4 => {
                    let v = self.hl();
                    self.store16(bus, v);
                }
                5 => {
                    let v = self.load16(bus);
                    self.set_hl(v);
                }
                6 => {
                    let a = self.operand16(bus);
                    self.write(bus, a, self.r[A]);
                    self.wz = u16::from_be_bytes([self.r[A], (a as u8).wrapping_add(1)]);
                }
                _ => {
                    let a = self.operand16(bus);
                    self.r[A] = self.read(bus, a);
                    self.wz = a.wrapping_add(1);
                }
            },
            (0, 3) => {
                bus.step(2);
                let v = self.rp(p);
                self.set_rp(p, if odd { v.wrapping_sub(1) } else { v.wrapping_add(1) });
            }
            (0, 4 | 5) => {
                let f = if z == 4 { Self::inc } else { Self::dec };
                if y == 6 {
                    let a = self.addr(bus, 5);
                    let v = self.read(bus, a);
                    bus.step(1);
                    let v = f(self, v);
                    self.write(bus, a, v);
                } else {
                    let v = f(self, self.get(y));
                    self.set(y, v);
                }
            }
            (0, 6) => {
                if y == 6 {
                    let a = self.addr(bus, 0);
                    let v = self.operand(bus);
                    if self.prefix != 0 {
                        bus.step(2);
                    }
                    self.write(bus, a, v);
                } else {
                    let v = self.operand(bus);
                    self.set(y, v);
                }
            }
            (0, _) => {
                let a = self.r[A];
                self.q = true;
                match y {
                    0..=3 => {
                        let keep = self.r[F] & (SF | ZF | PF);
                        self.r[A] = self.rotate(y, a);
                        self.r[F] = self.r[F] & (CF | XF | YF) | keep;
                    }
                    4 => self.daa(),
                    5 => {
                        self.r[A] = !a;
                        self.r[F] = self.r[F] & (SF | ZF | PF | CF) | HF | NF | !a & (XF | YF);
                    }
                    _ => {
                        let f = self.r[F];
                        let old = if q { 0 } else { f & (XF | YF) };
                        let c = if y == 6 { CF } else { flag(f & CF != 0, HF) | !f & CF };
                        self.r[F] = f & (SF | ZF | PF) | old | a & (XF | YF) | c;
                    }
                }
            }
            (1, _) if op == 0x76 => self.halted = true,
            (1, 6) => {
                let a = self.addr(bus, 5);
                self.r[y as usize] = self.read(bus, a);
            }
            (1, _) if y == 6 => {
                let a = self.addr(bus, 5);
                self.write(bus, a, self.r[z as usize]);
            }
            (1, _) => self.set(y, self.get(z)),
            (2, 6) => {
                let a = self.addr(bus, 5);
                let v = self.read(bus, a);
                self.alu(y, v);
            }
            (2, _) => self.alu(y, self.get(z)),
            (_, 0) => {
                bus.step(1);
                if self.cond(y) {
                    self.ret(bus);
                }
            }
            (_, 1) if !odd => {
                let v = self.pop(bus);
                if p == 3 { [self.r[A], self.r[F]] = v.to_be_bytes() } else { self.set_rp(p, v) }
            }
            (_, 1) => match p {
                0 => self.ret(bus),
                1 => self.r[..6].swap_with_slice(&mut self.alt[..6]),
                2 => self.pc = self.hl(),
                _ => {
                    bus.step(2);
                    self.sp = self.hl();
                }
            },
            (_, 2) => {
                self.wz = self.operand16(bus);
                if self.cond(y) {
                    self.pc = self.wz;
                }
            }
            (_, 3) => match y {
                0 => {
                    self.wz = self.operand16(bus);
                    self.pc = self.wz;
                }
                2 => {
                    let a = u16::from_be_bytes([self.r[A], self.operand(bus)]);
                    self.output(bus, a, self.r[A]);
                    self.wz = a & 0xFF00 | a.wrapping_add(1) & 0xFF;
                }
                3 => {
                    let a = u16::from_be_bytes([self.r[A], self.operand(bus)]);
                    self.r[A] = self.input(bus, a);
                    self.wz = a.wrapping_add(1);
                }
                4 => {
                    let v = self.hl();
                    self.wz = self.read16(bus, self.sp);
                    bus.step(1);
                    self.write(bus, self.sp, v as u8);
                    self.write(bus, self.sp.wrapping_add(1), (v >> 8) as u8);
                    bus.step(2);
                    self.set_hl(self.wz);
                }
                5 => {
                    // Toujours le vrai HL, même sous préfixe.
                    let (de, hl) = (self.pair(2), self.pair(H));
                    self.set_pair(2, hl);
                    self.set_pair(H, de);
                }
                6 => (self.iff1, self.iff2) = (false, false),
                _ => (self.iff1, self.iff2, self.ei) = (true, true, true),
            },
            (_, 4) => {
                self.wz = self.operand16(bus);
                if self.cond(y) {
                    self.call(bus, self.wz);
                }
            }
            (_, 5) if !odd => {
                bus.step(1);
                let v = if p == 3 { self.af() } else { self.rp(p) };
                self.push(bus, v);
            }
            // Les préfixes DD, ED et FD sont traités avant.
            (_, 5) => {
                self.wz = self.operand16(bus);
                self.call(bus, self.wz);
            }
            (_, 6) => {
                let v = self.operand(bus);
                self.alu(y, v);
            }
            _ => {
                self.wz = (y * 8) as u16;
                self.call(bus, self.wz);
            }
        }
    }

    fn store16(&mut self, bus: &mut impl Bus, v: u16) {
        let a = self.operand16(bus);
        self.wz = a.wrapping_add(1);
        self.write(bus, a, v as u8);
        self.write(bus, self.wz, (v >> 8) as u8);
    }
    fn load16(&mut self, bus: &mut impl Bus) -> u16 {
        let a = self.operand16(bus);
        self.wz = a.wrapping_add(1);
        self.read16(bus, a)
    }

    fn daa(&mut self) {
        let (a, f) = (self.r[A], self.r[F]);
        let mut d = 0;
        let mut c = f & CF;
        if c != 0 || a > 0x99 {
            d = 0x60;
            c = CF;
        }
        if f & HF != 0 || a & 15 > 9 {
            d += 6;
        }
        let r = if f & NF != 0 { a.wrapping_sub(d) } else { a.wrapping_add(d) };
        self.r[A] = r;
        self.r[F] = f & NF | c | szxy(r) | flag(parity(r), PF) | (a ^ r) & HF;
    }

    /// Codes CB. `at` : adresse déjà calculée pour (IX+d) et (IY+d).
    fn bits(&mut self, bus: &mut impl Bus, op: u8, at: Option<u16>) {
        let (x, y, z) = (op >> 6, op >> 3 & 7, op & 7);
        let mem = at.or((z == 6).then(|| self.pair(H)));
        let v = match mem {
            Some(a) => {
                let v = self.read(bus, a);
                bus.step(1);
                v
            }
            None => self.r[z as usize],
        };
        self.q = x < 2;
        let r = match x {
            0 => self.rotate(y, v),
            1 => {
                let t = v & 1 << y;
                let xy = if mem.is_some() { (self.wz >> 8) as u8 } else { v };
                self.r[F] = self.carry() | HF | t & SF | flag(t == 0, ZF | PF) | xy & (XF | YF);
                return;
            }
            2 => v & !(1 << y),
            _ => v | 1 << y,
        };
        if let Some(a) = mem {
            self.write(bus, a, r);
        }
        if z != 6 {
            self.r[z as usize] = r;
        }
    }

    fn extended(&mut self, bus: &mut impl Bus, op: u8) {
        let (x, y, z) = (op >> 6, op >> 3 & 7, op & 7);
        let (p, odd) = (y >> 1, y & 1 != 0);
        self.q = false;
        match (x, z) {
            (1, 0) => {
                let v = self.input(bus, self.bc());
                self.logic_flags(v);
                self.q = true;
                self.wz = self.bc().wrapping_add(1);
                if y != 6 {
                    self.r[y as usize] = v;
                }
            }
            (1, 1) => {
                let v = if y == 6 { 0 } else { self.r[y as usize] };
                self.output(bus, self.bc(), v);
                self.wz = self.bc().wrapping_add(1);
            }
            (1, 2) => {
                let (a, b) = (self.hl(), self.rp(p));
                self.wz = a.wrapping_add(1);
                bus.step(7);
                let f = if odd { Self::add } else { Self::sub };
                let lo = f(self, a as u8, b as u8, self.carry());
                let hi = f(self, (a >> 8) as u8, (b >> 8) as u8, self.carry());
                let v = u16::from_be_bytes([hi, lo]);
                self.set_hl(v);
                self.r[F] = self.r[F] & !ZF | flag(v == 0, ZF);
                self.q = true;
            }
            (1, 3) if odd => {
                let v = self.load16(bus);
                self.set_rp(p, v);
            }
            (1, 3) => self.store16(bus, self.rp(p)),
            (1, 4) => {
                let a = std::mem::take(&mut self.r[A]);
                self.alu(2, a);
            }
            (1, 5) => {
                self.ret(bus);
                self.iff1 = self.iff2;
            }
            (1, 6) => self.im = [0, 0, 1, 2][(y & 3) as usize],
            (1, _) => match y {
                0 | 1 => {
                    bus.step(1);
                    if y == 0 { self.i = self.r[A] } else { self.refresh = self.r[A] }
                }
                2 | 3 => {
                    bus.step(1);
                    let v = if y == 2 { self.i } else { self.refresh };
                    self.r[A] = v;
                    self.r[F] = self.carry() | szxy(v) | flag(self.iff2, PF);
                    (self.q, self.ld_air) = (true, true);
                }
                4 | 5 => {
                    let a = self.hl();
                    self.wz = a.wrapping_add(1);
                    let v = self.read(bus, a);
                    bus.step(4);
                    let acc = self.r[A];
                    let (m, n) = if y == 4 { (v >> 4 | acc << 4, v & 15) } else { (v << 4 | acc & 15, v >> 4) };
                    self.write(bus, a, m);
                    self.r[A] = acc & 0xF0 | n;
                    self.logic_flags(self.r[A]);
                    self.q = true;
                }
                _ => {}
            },
            (2, 0..=3) if y >= 4 => self.block(bus, z, odd, y >= 6),
            _ => {}
        }
    }

    /// ldi, cpi, ini, outi et leurs variantes décroissantes et répétées.
    fn block(&mut self, bus: &mut impl Bus, kind: u8, down: bool, repeat: bool) {
        self.q = true;
        let d = if down { 0xFFFF } else { 1 };
        let hl = self.pair(H);
        let again = match kind {
            0 | 1 => {
                let v = self.read(bus, hl);
                self.set_pair(H, hl.wrapping_add(d));
                let bc = self.bc().wrapping_sub(1);
                self.set_pair(B, bc);
                let a = self.r[A];
                let mut f = self.carry() | flag(bc != 0, PF);
                let n;
                if kind == 0 {
                    let de = self.pair(2);
                    self.write(bus, de, v);
                    self.set_pair(2, de.wrapping_add(d));
                    bus.step(2);
                    n = a.wrapping_add(v);
                    f |= self.r[F] & (SF | ZF);
                } else {
                    self.wz = self.wz.wrapping_add(d);
                    bus.step(5);
                    let r = a.wrapping_sub(v);
                    let h = (a ^ v ^ r) & HF;
                    n = r.wrapping_sub(h >> 4);
                    f |= NF | h | r & SF | flag(r == 0, ZF);
                }
                self.r[F] = f | n & XF | n << 4 & YF;
                bc != 0 && (kind == 0 || self.r[F] & ZF == 0)
            }
            _ => {
                bus.step(1);
                let (v, k);
                if kind == 2 {
                    let bc = self.bc();
                    self.wz = bc.wrapping_add(d);
                    v = self.input(bus, bc);
                    self.r[B] = self.r[B].wrapping_sub(1);
                    self.write(bus, hl, v);
                    self.set_pair(H, hl.wrapping_add(d));
                    k = self.r[C].wrapping_add(d as u8);
                } else {
                    v = self.read(bus, hl);
                    self.set_pair(H, hl.wrapping_add(d));
                    self.r[B] = self.r[B].wrapping_sub(1);
                    self.output(bus, self.bc(), v);
                    self.wz = self.bc().wrapping_add(d);
                    k = self.r[L];
                }
                let b = self.r[B];
                let sum = k as u16 + v as u16;
                self.r[F] = szxy(b) | flag(sum > 0xFF, CF | HF) | flag(v & 0x80 != 0, NF) | flag(parity(sum as u8 & 7 ^ b), PF);
                b != 0
            }
        };
        if !(repeat && again) {
            return;
        }
        bus.step(5);
        self.pc = self.pc.wrapping_sub(2);
        self.wz = self.pc.wrapping_add(1);
        self.r[F] = self.r[F] & !(XF | YF) | (self.pc >> 8) as u8 & (XF | YF);
        if kind >= 2 {
            let (f, b) = (self.r[F], self.r[B]);
            let (k, h) = match (f & CF != 0, f & NF != 0) {
                (true, true) => (b.wrapping_sub(1), b & 15 == 0),
                (true, false) => (b.wrapping_add(1), b & 15 == 15),
                _ => (b, f & HF != 0),
            };
            let p = (f & PF != 0) == parity(k & 7);
            self.r[F] = f & !(PF | HF) | flag(p, PF) | flag(h, HF);
        }
    }
}
