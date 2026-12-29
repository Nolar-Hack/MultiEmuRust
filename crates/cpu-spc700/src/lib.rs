//! Processeur sonore Sony SPC700 de la Super Nintendo, accès par accès.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub trait Bus {
    fn read(&mut self, a: u16) -> u8;
    fn write(&mut self, a: u16, v: u8);
    fn idle(&mut self);
}

const C: u8 = 1;
const Z: u8 = 2;
const I: u8 = 4;
const H: u8 = 8;
const B: u8 = 16;
const P: u8 = 32;
const V: u8 = 64;
const N: u8 = 128;

#[derive(Clone, Copy, PartialEq)]
enum Alu { Or, And, Eor, Cmp, Adc, Sbc, Ld }
#[derive(Clone, Copy)]
enum Mod { Asl, Rol, Lsr, Ror, Dec, Inc }
const MATH: [Alu; 8] = [Alu::Or, Alu::And, Alu::Eor, Alu::Cmp, Alu::Adc, Alu::Sbc, Alu::Ld, Alu::Ld];
const MODIFY: [Mod; 6] = [Mod::Asl, Mod::Rol, Mod::Lsr, Mod::Ror, Mod::Dec, Mod::Inc];

pub struct Spc700 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    pub stopped: bool,
}
persist!(Spc700 { a, x, y, s, p, pc, stopped });
impl Default for Spc700 {
    fn default() -> Self {
        Self { a: 0, x: 0, y: 0, s: 0xEF, p: 2, pc: 0, stopped: false }
    }
}

impl Spc700 {
    fn is(&self, f: u8) -> bool {
        self.p & f != 0
    }
    fn flag(&mut self, f: u8, on: bool) {
        self.p = if on { self.p | f } else { self.p & !f };
    }
    fn nz(&mut self, v: u8) -> u8 {
        self.p = self.p & !(N | Z) | v & N | if v == 0 { Z } else { 0 };
        v
    }
    fn nz16(&mut self, v: u16) {
        self.p = self.p & !(N | Z) | (v >> 8) as u8 & N | if v == 0 { Z } else { 0 };
    }

    fn fetch(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn fetch16(&mut self, b: &mut impl Bus) -> u16 {
        u16::from_le_bytes([self.fetch(b), self.fetch(b)])
    }
    fn direct(&self, a: u8) -> u16 {
        (self.is(P) as u16) << 8 | a as u16
    }
    fn load(&self, b: &mut impl Bus, a: u8) -> u8 {
        b.read(self.direct(a))
    }
    fn load16(&self, b: &mut impl Bus, a: u8) -> u16 {
        u16::from_le_bytes([self.load(b, a), self.load(b, a.wrapping_add(1))])
    }
    fn store(&self, b: &mut impl Bus, a: u8, v: u8) {
        b.write(self.direct(a), v);
    }
    fn push(&mut self, b: &mut impl Bus, v: u8) {
        b.write(0x100 | self.s as u16, v);
        self.s = self.s.wrapping_sub(1);
    }
    fn push_pc(&mut self, b: &mut impl Bus) {
        self.push(b, (self.pc >> 8) as u8);
        self.push(b, self.pc as u8);
    }
    fn pull(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        b.read(0x100 | self.s as u16)
    }
    fn pull16(&mut self, b: &mut impl Bus) -> u16 {
        u16::from_le_bytes([self.pull(b), self.pull(b)])
    }

    fn add(&mut self, x: u8, y: u8) -> u8 {
        let z = x as u16 + y as u16 + self.is(C) as u16;
        self.flag(C, z > 0xFF);
        let z = z as u8;
        self.flag(H, (x ^ y ^ z) & 0x10 != 0);
        self.flag(V, !(x ^ y) & (x ^ z) & 0x80 != 0);
        self.nz(z)
    }
    fn alu(&mut self, op: Alu, x: u8, y: u8) -> u8 {
        match op {
            Alu::Or => self.nz(x | y),
            Alu::And => self.nz(x & y),
            Alu::Eor => self.nz(x ^ y),
            Alu::Ld => self.nz(y),
            Alu::Adc => self.add(x, y),
            Alu::Sbc => self.add(x, !y),
            Alu::Cmp => {
                self.flag(C, x >= y);
                self.nz(x.wrapping_sub(y));
                x
            }
        }
    }
    fn change(&mut self, op: Mod, v: u8) -> u8 {
        let carry = self.is(C) as u8;
        let r = match op {
            Mod::Asl | Mod::Rol => {
                self.flag(C, v & 0x80 != 0);
                v << 1 | if matches!(op, Mod::Rol) { carry } else { 0 }
            }
            Mod::Lsr | Mod::Ror => {
                self.flag(C, v & 1 != 0);
                v >> 1 | if matches!(op, Mod::Ror) { carry << 7 } else { 0 }
            }
            Mod::Dec => v.wrapping_sub(1),
            Mod::Inc => v.wrapping_add(1),
        };
        self.nz(r)
    }
    fn ya(&self) -> u16 {
        u16::from_le_bytes([self.a, self.y])
    }
    fn set_ya(&mut self, v: u16) {
        [self.a, self.y] = v.to_le_bytes();
    }

    fn jump_near(&mut self, b: &mut impl Bus, take: bool, by: u8) {
        if take {
            b.idle();
            b.idle();
            self.pc = self.pc.wrapping_add(by as i8 as u16);
        }
    }
    /// Lecture perdue de l'octet suivant, puis `n` cycles internes.
    fn wait(&mut self, b: &mut impl Bus, n: usize) {
        b.read(self.pc);
        (0..n).for_each(|_| b.idle());
    }
    /// Adresse des opérations de l'accumulateur, colonnes 5 à 7.
    fn far(&mut self, b: &mut impl Bus, code: u8, write: bool) -> u16 {
        match code & 0x1F {
            5 => self.fetch16(b),
            0x15 | 0x16 => {
                let a = self.fetch16(b);
                b.idle();
                a.wrapping_add(if code & 1 != 0 { self.x } else { self.y } as u16)
            }
            6 => {
                b.read(self.pc);
                self.direct(self.x)
            }
            7 => {
                let a = self.fetch(b);
                b.idle();
                self.load16(b, a.wrapping_add(self.x))
            }
            _ => {
                let a = self.fetch(b);
                if !write {
                    b.idle();
                }
                let at = self.load16(b, a);
                if write {
                    b.idle();
                }
                at.wrapping_add(self.y as u16)
            }
        }
    }
    fn direct_indexed(&mut self, b: &mut impl Bus, index: u8) -> u8 {
        let a = self.fetch(b);
        b.idle();
        a.wrapping_add(index)
    }

    pub fn step(&mut self, b: &mut impl Bus) {
        if self.stopped {
            return self.wait(b, 1);
        }
        let code = self.fetch(b);
        let (group, op) = (code as usize >> 5, MATH[code as usize >> 5]);
        match code & 15 {
            1 => {
                self.wait(b, 1);
                self.push_pc(b);
                b.idle();
                let a = 0xFFDE - ((code as u16 >> 4) << 1);
                self.pc = u16::from_le_bytes([b.read(a), b.read(a + 1)]);
            }
            2 => {
                let a = self.fetch(b);
                let v = self.load(b, a);
                let bit = 1 << (code >> 5);
                self.store(b, a, if code & 0x10 == 0 { v | bit } else { v & !bit });
            }
            3 => {
                let a = self.fetch(b);
                let v = self.load(b, a);
                b.idle();
                let by = self.fetch(b);
                self.jump_near(b, (v >> (code >> 5) & 1 == 0) == (code & 0x10 != 0), by);
            }

            // Écritures : seule la rangée C-D échappe au schéma des calculs.
            4 if group == 6 => {
                let a = if code == 0xC4 { self.fetch(b) } else { self.direct_indexed(b, self.x) };
                self.load(b, a);
                self.store(b, a, self.a);
            }
            5..=7 if group == 6 => {
                let a = self.far(b, code, true);
                b.read(a);
                b.write(a, self.a);
            }
            4 => {
                let a = if code & 0x10 == 0 { self.fetch(b) } else { self.direct_indexed(b, self.x) };
                let v = self.load(b, a);
                self.a = self.alu(op, self.a, v);
            }
            5..=7 => {
                let a = self.far(b, code, false);
                let v = b.read(a);
                self.a = self.alu(op, self.a, v);
            }
            8 if code & 0x10 == 0 => {
                let v = self.fetch(b);
                if code == 0xC8 {
                    self.alu(Alu::Cmp, self.x, v);
                } else {
                    self.a = self.alu(op, self.a, v);
                }
            }
            8 | 9 if group < 6 => {
                // Vers la mémoire : immédiat, page directe, ou (X) et (Y).
                let (a, v, old);
                match code & 0x1F {
                    0x18 => {
                        v = self.fetch(b);
                        a = self.fetch(b);
                    }
                    0x19 => {
                        b.read(self.pc);
                        v = self.load(b, self.y);
                        a = self.x;
                    }
                    _ => {
                        let from = self.fetch(b);
                        v = self.load(b, from);
                        a = self.fetch(b);
                    }
                }
                old = self.load(b, a);
                let r = self.alu(op, old, v);
                if op == Alu::Cmp { b.idle() } else { self.store(b, a, r) }
            }
            8 | 9 | 0xB | 0xC if group >= 6 => self.index_ops(b, code),
            0xB => {
                let a = if code & 0x10 == 0 { self.fetch(b) } else { self.direct_indexed(b, self.x) };
                let v = self.load(b, a);
                let r = self.change(MODIFY[group], v);
                self.store(b, a, r);
            }
            0xC if code & 0x10 == 0 => {
                let a = self.fetch16(b);
                let v = b.read(a);
                let r = self.change(MODIFY[group], v);
                b.write(a, r);
            }
            0xC => {
                b.read(self.pc);
                self.a = self.change(MODIFY[group], self.a);
            }
            0xA if code & 0x10 == 0 => {
                let a = self.fetch16(b);
                let (bit, a) = (1 << (a >> 13), a & 0x1FFF);
                let v = b.read(a);
                let on = v & bit != 0;
                let c = self.is(C);
                if matches!(group, 0 | 1 | 4 | 6) {
                    b.idle();
                }
                match group {
                    0 => self.flag(C, c | on),
                    1 => self.flag(C, c | !on),
                    2 => self.flag(C, c & on),
                    3 => self.flag(C, c & !on),
                    4 => self.flag(C, c ^ on),
                    5 => self.flag(C, on),
                    6 => b.write(a, if c { v | bit } else { v & !bit }),
                    _ => b.write(a, v ^ bit),
                }
            }
            0xA => self.words(b, code),
            _ => self.other(b, code),
        }
    }

    /// Lectures et écritures de X et Y, rangées C à F.
    fn index_ops(&mut self, b: &mut impl Bus, code: u8) {
        match code {
            0xDC | 0xFC => {
                b.read(self.pc);
                self.y = self.change(if code == 0xDC { Mod::Dec } else { Mod::Inc }, self.y);
            }
            _ => {
                let of_x = code & 15 < 0xB;
                let a = match code {
                    0xC9 | 0xCC | 0xE9 | 0xEC => self.fetch16(b),
                    0xD9 | 0xF9 => {
                        let a = self.direct_indexed(b, self.y);
                        self.direct(a)
                    }
                    0xDB | 0xFB => {
                        let a = self.direct_indexed(b, self.x);
                        self.direct(a)
                    }
                    _ => {
                        let a = self.fetch(b);
                        self.direct(a)
                    }
                };
                let v = b.read(a);
                if code < 0xE0 {
                    b.write(a, if of_x { self.x } else { self.y });
                } else {
                    self.nz(v);
                    if of_x { self.x = v } else { self.y = v }
                }
            }
        }
    }

    fn words(&mut self, b: &mut impl Bus, code: u8) {
        let a = self.fetch(b);
        match code {
            0x1A | 0x3A => {
                let v = self.load(b, a) as u16;
                let v = v.wrapping_add(if code == 0x1A { 0xFFFF } else { 1 });
                self.store(b, a, v as u8);
                let v = v.wrapping_add((self.load(b, a.wrapping_add(1)) as u16) << 8);
                self.store(b, a.wrapping_add(1), (v >> 8) as u8);
                self.nz16(v);
            }
            0xDA => {
                self.load(b, a);
                self.store(b, a, self.a);
                self.store(b, a.wrapping_add(1), self.y);
            }
            0xFA => {
                let v = self.load(b, a);
                let to = self.fetch(b);
                self.store(b, to, v);
            }
            _ => {
                let low = self.load(b, a);
                if code != 0x5A {
                    b.idle();
                }
                let high = self.load(b, a.wrapping_add(1));
                let v = u16::from_le_bytes([low, high]);
                match code {
                    0x5A => {
                        self.flag(C, self.ya() >= v);
                        self.nz16(self.ya().wrapping_sub(v));
                    }
                    0xBA => {
                        self.set_ya(v);
                        self.nz16(v);
                    }
                    _ => {
                        let op = if code == 0x7A { Alu::Adc } else { Alu::Sbc };
                        self.flag(C, code != 0x7A);
                        self.a = self.alu(op, self.a, low);
                        self.y = self.alu(op, self.y, high);
                        self.flag(Z, self.ya() == 0);
                    }
                }
            }
        }
    }

    fn other(&mut self, b: &mut impl Bus, code: u8) {
        match code {
            0x10 | 0x30 | 0x50 | 0x70 | 0x90 | 0xB0 | 0xD0 | 0xF0 | 0x2F => {
                let f = [N, V, C, Z][code as usize >> 6];
                let by = self.fetch(b);
                self.jump_near(b, code == 0x2F || self.is(f) == (code & 0x20 != 0), by);
            }
            0x20 | 0x40 | 0x60 | 0x80 | 0xA0 | 0xC0 => {
                let f = match code { 0x20 | 0x40 => P, 0x60 | 0x80 => C, _ => I };
                self.wait(b, (f == I) as usize);
                self.flag(f, matches!(code, 0x40 | 0x80 | 0xA0));
            }
            0xE0 => {
                b.read(self.pc);
                self.p &= !(H | V);
            }
            0xED => {
                self.wait(b, 1);
                self.p ^= C;
            }
            0x0D | 0x2D | 0x4D | 0x6D => {
                b.read(self.pc);
                let v = [self.p, self.a, self.x, self.y][code as usize >> 5];
                self.push(b, v);
                b.idle();
            }
            0x8E | 0xAE | 0xCE | 0xEE => {
                self.wait(b, 1);
                let v = self.pull(b);
                *[&mut self.p, &mut self.a, &mut self.x, &mut self.y][code as usize >> 5 & 3] = v;
            }
            0x1D | 0x3D => {
                b.read(self.pc);
                self.x = self.change(if code == 0x1D { Mod::Dec } else { Mod::Inc }, self.x);
            }
            0x5D | 0x7D | 0x9D | 0xBD | 0xDD | 0xFD => {
                b.read(self.pc);
                match code {
                    0x5D => self.x = self.nz(self.a),
                    0x7D => self.a = self.nz(self.x),
                    0x9D => self.x = self.nz(self.s),
                    0xBD => self.s = self.x,
                    0xDD => self.a = self.nz(self.y),
                    _ => self.y = self.nz(self.a),
                }
            }
            0x8D | 0xAD | 0xCD => {
                let v = self.fetch(b);
                match code {
                    0x8D => self.y = self.nz(v),
                    0xCD => self.x = self.nz(v),
                    _ => _ = self.alu(Alu::Cmp, self.y, v),
                }
            }
            0x1E | 0x5E | 0x3E | 0x7E => {
                let a = if code & 0x20 == 0 { self.fetch16(b) } else {
                    let a = self.fetch(b);
                    self.direct(a)
                };
                let v = b.read(a);
                self.alu(Alu::Cmp, if code & 0x40 == 0 { self.x } else { self.y }, v);
            }
            0x8F => {
                let v = self.fetch(b);
                let a = self.fetch(b);
                self.load(b, a);
                self.store(b, a, v);
            }
            0x0E | 0x4E => {
                let a = self.fetch16(b);
                let v = b.read(a);
                self.nz(self.a.wrapping_sub(v));
                b.read(a);
                b.write(a, if code == 0x0E { v | self.a } else { v & !self.a });
            }
            0x2E | 0xDE => {
                let a = if code == 0x2E { self.fetch(b) } else { self.direct_indexed(b, self.x) };
                let v = self.load(b, a);
                b.idle();
                let by = self.fetch(b);
                self.jump_near(b, self.a != v, by);
            }
            0x6E => {
                let a = self.fetch(b);
                let v = self.load(b, a).wrapping_sub(1);
                self.store(b, a, v);
                let by = self.fetch(b);
                self.jump_near(b, v != 0, by);
            }
            0xFE => {
                self.wait(b, 1);
                let by = self.fetch(b);
                self.y = self.y.wrapping_sub(1);
                self.jump_near(b, self.y != 0, by);
            }
            0x0F => {
                b.read(self.pc);
                self.push_pc(b);
                self.push(b, self.p);
                b.idle();
                self.pc = u16::from_le_bytes([b.read(0xFFDE), b.read(0xFFDF)]);
                self.p = self.p & !I | B;
            }
            0x1F => {
                let a = self.fetch16(b).wrapping_add(self.x as u16);
                b.idle();
                self.pc = u16::from_le_bytes([b.read(a), b.read(a.wrapping_add(1))]);
            }
            0x3F => {
                let a = self.fetch16(b);
                b.idle();
                self.push_pc(b);
                b.idle();
                b.idle();
                self.pc = a;
            }
            0x4F => {
                let a = self.fetch(b);
                b.idle();
                self.push_pc(b);
                b.idle();
                self.pc = 0xFF00 | a as u16;
            }
            0x5F => self.pc = self.fetch16(b),
            0x6F => {
                self.wait(b, 1);
                self.pc = self.pull16(b);
            }
            0x7F => {
                self.wait(b, 1);
                self.p = self.pull(b);
                self.pc = self.pull16(b);
            }
            0x9E => {
                self.wait(b, 10);
                self.divide();
            }
            0xCF => {
                self.wait(b, 7);
                self.set_ya(self.y as u16 * self.a as u16);
                self.nz(self.y);
            }
            0x9F => {
                self.wait(b, 3);
                self.a = self.nz(self.a.rotate_left(4));
            }
            0xAF => {
                self.wait(b, 1);
                self.store(b, self.x, self.a);
                self.x = self.x.wrapping_add(1);
            }
            0xBF => {
                b.read(self.pc);
                let v = self.load(b, self.x);
                self.a = self.nz(v);
                self.x = self.x.wrapping_add(1);
                b.idle();
            }
            0xDF | 0xBE => {
                self.wait(b, 1);
                let add = code == 0xDF;
                let fix = |v: u8, n: u8| if add { v.wrapping_add(n) } else { v.wrapping_sub(n) };
                if self.is(C) == add || self.a > 0x99 {
                    self.a = fix(self.a, 0x60);
                    self.flag(C, add);
                }
                if self.is(H) == add || self.a & 15 > 9 {
                    self.a = fix(self.a, 6);
                }
                self.nz(self.a);
            }
            0xEF | 0xFF => {
                self.stopped = true;
                self.wait(b, 1);
            }
            _ => _ = b.read(self.pc),
        }
    }

    fn divide(&mut self) {
        let (ya, x) = (self.ya() as u32, self.x as u32);
        self.flag(H, self.y & 15 >= self.x & 15);
        self.flag(V, self.y >= self.x);
        if (self.y as u32) < x << 1 {
            (self.a, self.y) = ((ya / x) as u8, (ya % x) as u8);
        } else {
            // Le quotient ne tient pas sur 9 bits : la puce rend ce reste étrange.
            let rest = ya - (x << 9);
            self.a = 255u32.wrapping_sub(rest / (256 - x)) as u8;
            self.y = (x + rest % (256 - x)) as u8;
        }
        self.nz(self.a);
    }
}
