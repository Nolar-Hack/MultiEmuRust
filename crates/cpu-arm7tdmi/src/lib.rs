//! ARM7TDMI, le processeur de la Game Boy Advance : jeux d'instructions ARM et Thumb.
//!
//! Écrit en Rust d'après ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

/// Nature d'un accès au bus : des drapeaux à combiner.
pub const LOAD: u8 = 1;
pub const STORE: u8 = 2;
pub const FETCH: u8 = 4;
pub const BYTE: u8 = 8;
pub const HALF: u8 = 16;
pub const WORD: u8 = 32;
pub const SIGNED: u8 = 64;

pub trait Bus {
    /// `burst` : l'accès suit immédiatement le précédent, à l'adresse d'après.
    fn get(&mut self, mode: u8, a: u32, burst: bool) -> u32;
    fn set(&mut self, mode: u8, a: u32, v: u32, burst: bool);
    fn idle(&mut self);
    /// Interruption demandée, telle que vue au dernier accès.
    fn irq(&self) -> bool;
    /// Empêche un transfert de s'intercaler.
    fn lock(&mut self, _on: bool) {}
}

const USR: u8 = 0x10;
const FIQ: u8 = 0x11;
const IRQ: u8 = 0x12;
const SVC: u8 = 0x13;
const ABT: u8 = 0x17;
const UND: u8 = 0x1B;
const SYS: u8 = 0x1F;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Psr {
    pub mode: u8,
    pub t: bool,
    pub f: bool,
    pub i: bool,
    pub v: bool,
    pub c: bool,
    pub z: bool,
    pub n: bool,
}
persist!(Psr { mode, t, f, i, v, c, z, n });
impl Psr {
    pub fn bits(self) -> u32 {
        self.mode as u32 | (self.t as u32) << 5 | (self.f as u32) << 6 | (self.i as u32) << 7 | (self.v as u32) << 28
            | (self.c as u32) << 29 | (self.z as u32) << 30 | (self.n as u32) << 31
    }
    pub fn set(&mut self, field: u32, v: u32) {
        let bit = |n: u32| v >> n & 1 != 0;
        if field & 1 != 0 {
            self.mode = v as u8 & 0x1F | 0x10;
            (self.t, self.f, self.i) = (bit(5), bit(6), bit(7));
        }
        if field & 8 != 0 {
            (self.v, self.c, self.z, self.n) = (bit(28), bit(29), bit(30), bit(31));
        }
    }
    pub fn from_bits(v: u32) -> Self {
        let mut p = Self::default();
        p.set(9, v);
        p
    }
}

#[derive(Clone, Copy, Default)]
struct Slot {
    at: u32,
    code: u32,
    thumb: bool,
    irq: bool,
}
persist!(Slot { at, code, thumb, irq });

#[derive(Clone)]
pub struct Cpu {
    /// Registres visibles dans le mode en cours.
    pub r: [u32; 16],
    pub cpsr: Psr,
    /// r13, r14 et état sauvé de chaque mode, dans l'ordre de `bank`.
    pub banked: [[u32; 2]; 7],
    pub saved: [Psr; 7],
    /// r8 à r12 : ordinaires, puis ceux du mode FIQ.
    pub high: [[u32; 5]; 2],
    fetch: Slot,
    decode: Slot,
    run: Slot,
    reload: bool,
    burst: bool,
    carry: bool,
}
persist!(Cpu { r, cpsr, banked, saved, high, fetch, decode, run, reload, burst, carry });

fn bank(mode: u8) -> usize {
    match mode {
        USR | SYS => 0,
        FIQ => 1,
        IRQ => 2,
        SVC => 3,
        ABT => 4,
        UND => 5,
        _ => 6,
    }
}

impl Default for Cpu {
    fn default() -> Self {
        let mut c = Self {
            r: [0; 16], cpsr: Psr { mode: USR, ..Psr::default() }, banked: [[0; 2]; 7], saved: [Psr { mode: USR, ..Psr::default() }; 7], high: [[0; 5]; 2],
            fetch: Slot::default(), decode: Slot::default(), run: Slot::default(), reload: true, burst: false, carry: false,
        };
        c.cpsr.f = true;
        c.exception(SVC, 0);
        c
    }
}

impl Cpu {
    /// Change de mode en échangeant les registres propres à chacun.
    fn switch(&mut self, mode: u8) {
        let (from, to) = (bank(self.cpsr.mode), bank(mode));
        self.cpsr.mode = mode;
        if from == to {
            return;
        }
        self.banked[from] = [self.r[13], self.r[14]];
        [self.r[13], self.r[14]] = self.banked[to];
        if (from == 1) != (to == 1) {
            self.high[(from == 1) as usize].copy_from_slice(&self.r[8..13]);
            self.r[8..13].copy_from_slice(&self.high[(to == 1) as usize]);
        }
    }
    pub fn set_cpsr(&mut self, field: u32, v: u32) {
        let mut p = self.cpsr;
        p.set(field, v);
        self.switch(p.mode);
        self.cpsr = p;
    }
    fn spsr(&self) -> Psr {
        self.saved[bank(self.cpsr.mode)]
    }
    fn has_spsr(&self) -> bool {
        matches!(bank(self.cpsr.mode), 1..=5)
    }
    fn restore(&mut self) {
        if self.has_spsr() {
            self.set_cpsr(9, self.spsr().bits());
        } else {
            // Aucun état sauvé dans ce mode.
            self.set_cpsr(9, 0);
        }
    }

    /// Démarre directement à une adresse.
    pub fn jump(&mut self, a: u32) {
        self.put(15, a);
    }
    pub fn pc(&self) -> u32 {
        self.run.at
    }
    /// Remplit la file d'instructions sans passer par le bus : pour les essais.
    pub fn prime(&mut self, run: u32, decode: u32, at: u32) {
        let size = if self.cpsr.t { 2 } else { 4 };
        (self.reload, self.burst) = (false, false);
        self.decode = Slot { at, code: run, thumb: self.cpsr.t, irq: false };
        self.fetch = Slot { at: at.wrapping_add(size), code: decode, ..Slot::default() };
    }

    #[doc(hidden)]
    pub fn decode_thumb(&mut self, on: bool) {
        self.decode.thumb = on;
    }
    /// Après un saut, relit les deux instructions suivantes ; pour les essais.
    #[doc(hidden)]
    pub fn refill(&mut self, b: &mut impl Bus) -> bool {
        if !std::mem::take(&mut self.reload) {
            return false;
        }
        let (mode, size) = if self.cpsr.t { (FETCH | HALF, 2) } else { (FETCH | WORD, 4) };
        for i in 0..2 {
            self.read(b, mode, self.r[15].wrapping_add(size * i));
        }
        self.r[15] = self.r[15].wrapping_add(size * 2);
        true
    }

    #[inline(always)]
    fn put(&mut self, d: usize, v: u32) {
        if d == 15 {
            self.r[15] = v & !1;
            self.reload = true;
        } else if d >= 13 && bank(self.cpsr.mode) == 6 {
            self.r[d] = 0;
        } else {
            self.r[d] = v;
        }
    }

    #[inline(always)]
    fn idle(&mut self, b: &mut impl Bus) {
        self.burst = false;
        b.idle();
    }
    #[inline(always)]
    fn read(&mut self, b: &mut impl Bus, mode: u8, a: u32) -> u32 {
        let v = b.get(mode, a, self.burst);
        self.burst = true;
        v
    }
    #[inline(always)]
    fn write(&mut self, b: &mut impl Bus, a: u32, v: u32) {
        b.set(WORD, a, v, self.burst);
        self.burst = true;
    }
    #[inline(always)]
    fn load(&mut self, b: &mut impl Bus, mode: u8, a: u32) -> u32 {
        self.burst = false;
        let mut v = b.get(LOAD | mode, a, false);
        let mut turn = a & 3;
        if mode & HALF != 0 {
            turn &= 1;
            v = if mode & SIGNED != 0 { v as i16 as u32 } else { v as u16 as u32 };
        }
        if mode & BYTE != 0 {
            turn = 0;
            v = if mode & SIGNED != 0 { v as i8 as u32 } else { v as u8 as u32 };
        }
        if mode & SIGNED != 0 { (v as i32 >> (turn * 8)) as u32 } else { v.rotate_right(turn * 8) }
    }
    #[inline(always)]
    fn store(&mut self, b: &mut impl Bus, mode: u8, a: u32, mut v: u32) {
        self.burst = false;
        if mode & HALF != 0 {
            v = (v & 0xFFFF) * 0x1_0001;
        }
        if mode & BYTE != 0 {
            v = (v & 0xFF) * 0x101_0101;
        }
        b.set(STORE | mode, a, v, false);
    }

    #[inline(always)]
    fn next(&mut self, b: &mut impl Bus) {
        self.run = self.decode;
        self.run.irq &= b.irq();
        self.decode = self.fetch;
        self.decode.thumb = self.cpsr.t;
        self.decode.irq = !self.cpsr.i;
        let (mode, size) = if self.cpsr.t { (FETCH | HALF, 2) } else { (FETCH | WORD, 4) };
        self.r[15] = self.r[15].wrapping_add(size);
        self.fetch.at = self.r[15];
        self.fetch.code = self.read(b, mode, self.r[15]);
    }

    /// Exécute une instruction.
    #[inline]
    pub fn step(&mut self, b: &mut impl Bus) {
        if self.reload {
            self.reload = false;
            self.burst = false;
            self.fetch.at = self.r[15];
            let mode = FETCH | if self.cpsr.t { HALF } else { WORD };
            self.fetch.code = self.read(b, mode, self.r[15]);
            self.next(b);
        }
        self.next(b);
        if self.run.irq {
            self.exception(IRQ, 0x18);
            if self.run.thumb {
                self.r[14] = self.r[14].wrapping_add(2);
            }
            return;
        }
        let op = self.run.code;
        if self.run.thumb {
            self.thumb(b, op & 0xFFFF);
        } else if op >> 28 == 14 || self.test(op >> 28) {
            self.arm(b, op);
        }
    }

    fn exception(&mut self, mode: u8, a: u32) {
        let p = self.cpsr;
        self.switch(mode);
        self.saved[bank(mode)] = p;
        self.cpsr.t = false;
        self.cpsr.i = true;
        self.r[14] = self.decode.at;
        self.put(15, a);
    }

    fn test(&self, cond: u32) -> bool {
        let p = &self.cpsr;
        match cond {
            0 => p.z,
            1 => !p.z,
            2 => p.c,
            3 => !p.c,
            4 => p.n,
            5 => !p.n,
            6 => p.v,
            7 => !p.v,
            8 => p.c && !p.z,
            9 => !p.c || p.z,
            10 => p.n == p.v,
            11 => p.n != p.v,
            12 => !p.z && p.n == p.v,
            13 => p.z || p.n != p.v,
            14 => true,
            _ => false,
        }
    }

    // Calculs. `keep` : ne pas toucher aux indicateurs.

    #[inline(always)]
    fn add(&mut self, a: u32, b: u32, c: bool, keep: bool) -> u32 {
        let v = a.wrapping_add(b).wrapping_add(c as u32);
        if !keep {
            let over = !(a ^ b) & (a ^ v);
            self.cpsr.v = over >> 31 != 0;
            self.cpsr.c = (over ^ a ^ b ^ v) >> 31 != 0;
            self.cpsr.z = v == 0;
            self.cpsr.n = v >> 31 != 0;
        }
        v
    }
    #[inline(always)]
    fn sub(&mut self, a: u32, b: u32, c: bool, keep: bool) -> u32 {
        self.add(a, !b, c, keep)
    }
    #[inline(always)]
    fn bit(&mut self, v: u32, keep: bool) -> u32 {
        if !keep {
            self.cpsr.c = self.carry;
            self.cpsr.z = v == 0;
            self.cpsr.n = v >> 31 != 0;
        }
        v
    }
    /// Décalages, `n` jusqu'à 255. La retenue sortante va dans `carry`.
    #[inline(always)]
    fn shift(&mut self, kind: u32, v: u32, n: u32) -> u32 {
        self.carry = self.cpsr.c;
        if n == 0 {
            return v;
        }
        match kind {
            0 => {
                self.carry = n <= 32 && v >> (32 - n) & 1 != 0;
                if n > 31 { 0 } else { v << n }
            }
            1 => {
                self.carry = n <= 32 && v >> (n - 1) & 1 != 0;
                if n > 31 { 0 } else { v >> n }
            }
            2 => {
                self.carry = v >> (n - 1).min(31) & 1 != 0;
                (v as i32 >> n.min(31)) as u32
            }
            _ => {
                let v = v.rotate_right(n & 31);
                self.carry = v >> 31 != 0;
                v
            }
        }
    }
    /// Décalage par une constante : zéro y prend un sens particulier.
    #[inline(always)]
    fn shift_by(&mut self, kind: u32, v: u32, n: u32) -> u32 {
        match (kind, n) {
            (1 | 2, 0) => self.shift(kind, v, 32),
            (3, 0) => {
                self.carry = v & 1 != 0;
                (self.cpsr.c as u32) << 31 | v >> 1
            }
            _ => self.shift(kind, v, n),
        }
    }
    fn mul(&mut self, b: &mut impl Bus, sum: u32, x: u32, y: u32, keep: bool) -> u32 {
        self.idle(b);
        for n in [8, 16, 24] {
            if y >> n != 0 && y >> n != u32::MAX >> n {
                self.idle(b);
            }
        }
        let v = sum.wrapping_add(x.wrapping_mul(y));
        if !keep {
            self.cpsr.z = v == 0;
            self.cpsr.n = v >> 31 != 0;
        }
        v
    }

    fn alu(&mut self, op: u32, x: u32, y: u32) {
        let (d, keep) = ((op >> 12 & 15) as usize, op >> 20 & 1 == 0);
        let c = self.cpsr.c;
        let v = match op >> 21 & 15 {
            0 => self.bit(x & y, keep),
            1 => self.bit(x ^ y, keep),
            2 => self.sub(x, y, true, keep),
            3 => self.sub(y, x, true, keep),
            4 => self.add(x, y, false, keep),
            5 => self.add(x, y, c, keep),
            6 => self.sub(x, y, c, keep),
            7 => self.sub(y, x, c, keep),
            m @ 8..=11 => {
                match m {
                    8 => self.bit(x & y, keep),
                    9 => self.bit(x ^ y, keep),
                    10 => self.sub(x, y, true, keep),
                    _ => self.add(x, y, false, keep),
                };
                if d == 15 && !keep && self.has_spsr() {
                    self.restore();
                }
                return;
            }
            12 => self.bit(x | y, keep),
            13 => self.bit(y, keep),
            14 => self.bit(x & !y, keep),
            _ => self.bit(!y, keep),
        };
        self.put(d, v);
        if d == 15 && !keep && self.has_spsr() {
            self.restore();
        }
    }

    fn set_status(&mut self, op: u32, v: u32) {
        let field = op >> 16 & 15;
        if op >> 22 & 1 != 0 {
            if self.has_spsr() {
                self.saved[bank(self.cpsr.mode)].set(field, v);
            }
        } else {
            self.set_cpsr(if self.cpsr.mode == USR { field & !1 } else { field }, v);
            if self.cpsr.t {
                self.r[15] = self.r[15].wrapping_add(2);
            }
        }
    }

    fn arm(&mut self, b: &mut impl Bus, op: u32) {
        let reg = |n: u32| (op >> n & 15) as usize;
        let on = |n: u32| op >> n & 1 != 0;
        let (n, d, m) = (reg(16), reg(12), reg(0));
        match op >> 25 & 7 {
            0 if op & 0x90 == 0x90 => {
                match op >> 5 & 3 {
                    0 if on(24) => {
                        // Échange avec la mémoire.
                        let mode = if on(22) { BYTE } else { WORD };
                        b.lock(true);
                        let v = self.load(b, mode, self.r[n]);
                        let w = self.r[m].wrapping_add(if m == 15 { 4 } else { 0 });
                        self.store(b, mode, self.r[n], w);
                        b.lock(false);
                        self.idle(b);
                        self.put(d, v);
                    }
                    0 if on(23) => {
                        let (x, y) = (self.r[m], self.r[reg(8)]);
                        self.idle(b);
                        self.idle(b);
                        if on(21) {
                            self.idle(b);
                        }
                        for n in [8, 16, 24] {
                            if y >> n != 0 && (!on(22) || y >> n != u32::MAX >> n) {
                                self.idle(b);
                            }
                        }
                        let mut v = if on(22) { (x as i32 as i64 * y as i32 as i64) as u64 } else { x as u64 * y as u64 };
                        if on(21) {
                            v = v.wrapping_add((self.r[n] as u64) << 32 | self.r[d] as u64);
                        }
                        if d != 15 {
                            self.put(d, v as u32);
                        }
                        if n != 15 {
                            self.put(n, (v >> 32) as u32);
                        }
                        if on(20) {
                            self.cpsr.z = v == 0;
                            self.cpsr.n = v >> 63 != 0;
                        }
                    }
                    0 => {
                        if on(21) {
                            self.idle(b);
                        }
                        let sum = if on(21) { self.r[d] } else { 0 };
                        let v = self.mul(b, sum, self.r[m], self.r[reg(8)], !on(20));
                        if n != 15 {
                            self.put(n, v);
                        }
                    }
                    kind => {
                        // Demi-mots et octets signés.
                        let by = if on(22) { op & 15 | op >> 4 & 0xF0 } else { self.r[m] };
                        let mode = match kind { 1 => HALF, 2 => BYTE | SIGNED, _ => HALF | SIGNED };
                        self.transfer(b, op, mode, by, 4);
                    }
                }
            }
            0 if op & 0x0190_0000 == 0x0100_0000 => {
                // Comparaisons sans indicateurs : accès à l'état et sauts.
                match (on(21), on(4)) {
                    (true, true) => {
                        let v = self.r[m];
                        if op >> 16 & 9 == 9 {
                            if on(22) { self.saved[bank(self.cpsr.mode)].t = v & 1 != 0 } else { self.cpsr.t = v & 1 != 0 }
                        } else {
                            self.set_status(op, v);
                        }
                        self.put(d, v);
                    }
                    (true, false) => {
                        let v = self.shift_by(op >> 5 & 3, self.r[m], op >> 7 & 31);
                        self.set_status(op, v);
                    }
                    _ => {
                        let v = if on(22) && self.has_spsr() { self.spsr() } else { self.cpsr };
                        self.put(d, v.bits());
                    }
                }
            }
            0 => {
                let (x, y) = if on(4) {
                    // Décalage par registre : le compteur a pris de l'avance.
                    let late = |n: usize| if n == 15 { 4 } else { 0 };
                    let (by, x, y) = (self.r[reg(8)] & 0xFF, self.r[n].wrapping_add(late(n)), self.r[m].wrapping_add(late(m)));
                    self.idle(b);
                    (x, self.shift(op >> 5 & 3, y, by))
                } else {
                    (self.r[n], self.shift_by(op >> 5 & 3, self.r[m], op >> 7 & 31))
                };
                self.alu(op, x, y);
            }
            1 => {
                let turn = op >> 7 & 30;
                self.carry = self.cpsr.c;
                let y = if turn != 0 { self.shift(3, op & 0xFF, turn) } else { op & 0xFF };
                if op & 0x0190_0000 == 0x0100_0000 {
                    if on(21) { self.set_status(op, y) } else { self.put(d, self.r[n]) }
                } else {
                    self.alu(op, self.r[n], y);
                }
            }
            2 => self.transfer(b, op, if on(22) { BYTE } else { WORD }, op & 0xFFF, 0),
            3 if !on(4) => {
                let by = self.shift_by(op >> 5 & 3, self.r[m], op >> 7 & 31);
                self.transfer(b, op, if on(22) { BYTE } else { WORD }, by, 0);
            }
            4 => self.block(b, op),
            5 => {
                if on(24) {
                    self.put(14, self.r[15].wrapping_sub(4));
                }
                let by = (op << 8) as i32 >> 6;
                self.put(15, self.r[15].wrapping_add(by as u32));
            }
            7 if on(24) => self.exception(SVC, 8),
            // Coprocesseur de débogage : présent, sans effet.
            7 if op >> 8 & 15 == 14 && on(4) => {
                if on(20) {
                    self.put(d, 0);
                }
            }
            7 if op >> 8 & 15 == 0 && !on(4) => {}
            _ => self.exception(UND, 4),
        }
    }

    /// Lecture ou écriture d'une valeur, avec déplacement de l'adresse.
    #[inline(always)]
    fn transfer(&mut self, b: &mut impl Bus, op: u32, mode: u8, by: u32, late: u32) {
        let on = |n: u32| op >> n & 1 != 0;
        let (n, d) = ((op >> 16 & 15) as usize, (op >> 12 & 15) as usize);
        let base = self.r[n];
        let mut v = self.r[d].wrapping_add(if d == 15 { 4 } else { 0 });
        let moved = if on(23) { base.wrapping_add(by) } else { base.wrapping_sub(by) };
        let at = if on(24) { moved } else { base };
        if on(20) { v = self.load(b, mode, at) } else { self.store(b, mode, at, v) }
        if !on(24) || on(21) {
            self.put(n, moved.wrapping_add(if n == 15 { late } else { 0 }));
        }
        if on(20) {
            self.idle(b);
            self.put(d, v);
        }
    }

    fn block(&mut self, b: &mut impl Bus, op: u32) {
        let on = |n: u32| op >> n & 1 != 0;
        let n = (op >> 16 & 15) as usize;
        let mut list = op & 0xFFFF;
        let count = if list == 0 { 16 } else { list.count_ones() } * 4;
        let base = self.r[n];
        let end = if on(23) { base.wrapping_add(count) } else { base.wrapping_sub(count) };
        let mut at = match (on(23), on(24)) {
            (true, false) => base,
            (true, true) => base.wrapping_add(4),
            (false, true) => end,
            (false, false) => end.wrapping_add(4),
        };
        let load = on(20);
        let mode = self.cpsr.mode;
        // « ^ » : registres du mode utilisateur.
        let user = on(22) && !(load && list >> 15 & 1 != 0);
        if user {
            self.switch(USR);
        }
        if on(21) && load && list >> n & 1 == 0 {
            self.put(n, end);
        }
        self.burst = false;
        if list == 0 {
            list = 0x8000;
        }
        for m in (0..16).filter(|m| list >> m & 1 != 0) {
            if load {
                let v = self.read(b, WORD, at);
                self.put(m, v);
            } else {
                self.write(b, at, self.r[m].wrapping_add(if m == 15 { 4 } else { 0 }));
                if on(21) && n != 15 {
                    self.put(n, end);
                }
            }
            at = at.wrapping_add(4);
        }
        if user {
            self.switch(mode);
        }
        if load {
            self.idle(b);
            if on(22) && list >> 15 & 1 != 0 && self.has_spsr() {
                self.restore();
            }
        } else {
            self.burst = false;
        }
    }

    fn thumb(&mut self, b: &mut impl Bus, op: u32) {
        let low = |n: u32| (op >> n & 7) as usize;
        let (d, n, m) = (low(0), low(3), low(6));
        let imm = op >> 6 & 31;
        match op >> 11 {
            0..=2 => {
                let v = self.shift_by(op >> 11, self.r[n], imm);
                self.r[d] = self.bit(v, false);
            }
            3 => {
                let (x, y) = (self.r[n], if op >> 10 & 1 != 0 { m as u32 } else { self.r[m] });
                self.r[d] = if op >> 9 & 1 != 0 { self.sub(x, y, true, false) } else { self.add(x, y, false, false) };
            }
            4..=7 => {
                let (d, y) = (low(8), op & 0xFF);
                let x = self.r[d];
                self.carry = self.cpsr.c;
                match op >> 11 & 3 {
                    0 => self.r[d] = self.bit(y, false),
                    1 => {
                        self.sub(x, y, true, false);
                    }
                    2 => self.r[d] = self.add(x, y, false, false),
                    _ => self.r[d] = self.sub(x, y, true, false),
                }
            }
            8 if op & 0x400 == 0 => {
                let (x, y, c) = (self.r[d], self.r[n], self.cpsr.c);
                self.carry = c;
                let v = match op >> 6 & 15 {
                    0 => self.bit(x & y, false),
                    1 => self.bit(x ^ y, false),
                    k @ (2 | 3 | 4 | 7) => {
                        let v = self.shift(if k == 7 { 3 } else { k - 2 }, x, y & 0xFF);
                        self.bit(v, false);
                        self.idle(b);
                        v
                    }
                    5 => self.add(x, y, c, false),
                    6 => self.sub(x, y, c, false),
                    8 => {
                        self.bit(x & y, false);
                        return;
                    }
                    9 => self.sub(0, y, true, false),
                    10 => {
                        self.sub(x, y, true, false);
                        return;
                    }
                    11 => {
                        self.add(x, y, false, false);
                        return;
                    }
                    12 => self.bit(x | y, false),
                    13 => self.mul(b, 0, y, x, false),
                    14 => self.bit(x & !y, false),
                    _ => self.bit(!y, false),
                };
                self.r[d] = v;
            }
            8 => {
                let (d, m) = (d | (op >> 4 & 8) as usize, (op >> 3 & 15) as usize);
                let v = self.r[m];
                match op >> 8 & 3 {
                    0 => self.put(d, self.r[d].wrapping_add(v)),
                    1 => {
                        self.sub(self.r[d], v, true, false);
                    }
                    2 => self.put(d, v),
                    _ => {
                        self.cpsr.t = v & 1 != 0;
                        self.put(15, v);
                    }
                }
            }
            9 => {
                let v = self.load(b, WORD, (self.r[15] & !3).wrapping_add((op & 0xFF) << 2));
                self.r[low(8)] = v;
                self.idle(b);
            }
            10 | 11 => {
                let at = self.r[n].wrapping_add(self.r[m]);
                let mode = match op >> 9 & 7 { 0 | 4 => WORD, 1 | 5 => HALF, 2 | 6 => BYTE, 3 => BYTE | SIGNED, _ => HALF | SIGNED };
                if op >> 9 & 7 < 3 {
                    self.store(b, mode, at, self.r[d]);
                } else {
                    self.r[d] = self.load(b, mode, at);
                    self.idle(b);
                }
            }
            k @ 12..=19 => {
                let (mode, at, d) = match k {
                    12 | 13 => (WORD, self.r[n].wrapping_add(imm * 4), d),
                    14 | 15 => (BYTE, self.r[n].wrapping_add(imm), d),
                    16 | 17 => (HALF, self.r[n].wrapping_add(imm * 2), d),
                    _ => (WORD, self.r[13].wrapping_add((op & 0xFF) * 4), low(8)),
                };
                if k & 1 == 0 {
                    self.store(b, mode, at, self.r[d]);
                } else {
                    self.r[d] = self.load(b, mode, at);
                    self.idle(b);
                }
            }
            20 => self.r[low(8)] = (self.r[15] & !3).wrapping_add((op & 0xFF) * 4),
            21 => self.r[low(8)] = self.r[13].wrapping_add((op & 0xFF) * 4),
            22 | 23 if op & 0x0F00 == 0 => {
                let by = (op & 0x7F) * 4;
                self.r[13] = if op & 0x80 == 0 { self.r[13].wrapping_add(by) } else { self.r[13].wrapping_sub(by) };
            }
            k @ (22 | 23) if op & 0x600 == 0x400 => {
                let load = k == 23;
                let mut list = op & 0xFF;
                if op & 0x100 != 0 {
                    list |= if load { 0x8000 } else { 0x4000 };
                }
                let count = if list == 0 { 16 } else { list.count_ones() } * 4;
                let mut at = self.r[13];
                if load { self.r[13] = at.wrapping_add(count) } else { at = at.wrapping_sub(count) }
                self.burst = false;
                if list == 0 {
                    list = 0x8000;
                }
                for m in (0..16).filter(|m| list >> m & 1 != 0) {
                    if load {
                        let v = self.read(b, WORD, at);
                        self.put(m, v);
                    } else {
                        self.write(b, at, self.r[m].wrapping_add(if m == 15 { 2 } else { 0 }));
                    }
                    at = at.wrapping_add(4);
                }
                if load {
                    self.idle(b);
                } else {
                    self.burst = false;
                    self.r[13] = self.r[13].wrapping_sub(count);
                }
            }
            k @ (24 | 25) => {
                let n = low(8);
                let mut list = op & 0xFF;
                let mut at = self.r[n];
                let end = at.wrapping_add(if list == 0 { 16 } else { list.count_ones() } * 4);
                if k == 25 && list >> n & 1 == 0 {
                    self.r[n] = end;
                }
                self.burst = false;
                if list == 0 {
                    list = 0x8000;
                }
                for m in (0..16).filter(|m| list >> m & 1 != 0) {
                    if k == 25 {
                        let v = self.read(b, WORD, at);
                        self.put(m, v);
                    } else {
                        self.write(b, at, self.r[m].wrapping_add(if m == 15 { 2 } else { 0 }));
                        self.r[n] = end;
                    }
                    at = at.wrapping_add(4);
                }
                if k == 25 { self.idle(b) } else { self.burst = false }
            }
            26 | 27 if op >> 8 & 15 == 15 => self.exception(SVC, 8),
            26 | 27 if op >> 8 & 15 != 14 => {
                if self.test(op >> 8 & 15) {
                    self.put(15, self.r[15].wrapping_add((op as i8 as i32 * 2) as u32));
                }
            }
            28 => self.put(15, self.r[15].wrapping_add(((op << 21) as i32 >> 20) as u32)),
            30 => self.put(14, self.r[15].wrapping_add(((op << 21) as i32 >> 9) as u32)),
            31 => {
                let v = self.r[14].wrapping_add((op & 0x7FF) * 2);
                self.put(15, v);
                self.put(14, self.decode.at | 1);
            }
            _ => self.exception(UND, 4),
        }
    }
}
