//! Processeur Sharp SM83 (Game Boy, Game Boy Color).
//!
//! Chaque accès au bus dure un cycle machine : c'est le bus qui fait avancer
//! le reste de la console, ce qui donne la précision au cycle près.

use emu_core::persist;

pub trait Bus {
    fn read(&mut self, addr: u16) -> u8;
    fn write(&mut self, addr: u16, v: u8);
    /// Cycle machine sans accès mémoire.
    fn idle(&mut self);
    /// Interruptions demandées et autorisées (IE & IF).
    fn pending(&self) -> u8;
    fn ack(&mut self, bit: u8);
    /// Instruction STOP (bascule de vitesse sur Game Boy Color).
    fn stop(&mut self);
}

const F: usize = 6;
const A: usize = 7;
const ZF: u8 = 0x80;
const NF: u8 = 0x40;
const HF: u8 = 0x20;
const CF: u8 = 0x10;

#[derive(Default, Clone)]
pub struct Sm83 {
    /// B C D E H L F A : l'ordre du codage des instructions.
    pub r: [u8; 8],
    pub sp: u16,
    pub pc: u16,
    pub ime: bool,
    ei_pending: bool,
    pub halted: bool,
    halt_bug: bool,
    /// Bloqué par une instruction illégale, comme la vraie puce.
    locked: bool,
}
persist!(Sm83 { r, sp, pc, ime, ei_pending, halted, halt_bug, locked });

impl Sm83 {
    pub fn af(&self) -> u16 {
        (self.r[A] as u16) << 8 | self.r[F] as u16
    }
    pub fn set_af(&mut self, v: u16) {
        self.r[A] = (v >> 8) as u8;
        self.r[F] = v as u8 & 0xF0;
    }
    /// 0 = BC, 1 = DE, 2 = HL, 3 = SP.
    pub fn rp(&self, i: usize) -> u16 {
        if i == 3 { self.sp } else { (self.r[i * 2] as u16) << 8 | self.r[i * 2 + 1] as u16 }
    }
    pub fn set_rp(&mut self, i: usize, v: u16) {
        if i == 3 {
            self.sp = v;
        } else {
            self.r[i * 2] = (v >> 8) as u8;
            self.r[i * 2 + 1] = v as u8;
        }
    }

    fn flag(&self, m: u8) -> bool {
        self.r[F] & m != 0
    }
    fn flags(&mut self, z: bool, n: bool, h: bool, c: bool) {
        self.r[F] = (z as u8) << 7 | (n as u8) << 6 | (h as u8) << 5 | (c as u8) << 4;
    }
    fn cond(&self, y: u8) -> bool {
        match y & 3 {
            0 => !self.flag(ZF),
            1 => self.flag(ZF),
            2 => !self.flag(CF),
            _ => self.flag(CF),
        }
    }

    fn fetch(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.pc);
        if self.halt_bug {
            self.halt_bug = false;
        } else {
            self.pc = self.pc.wrapping_add(1);
        }
        v
    }
    fn fetch16(&mut self, b: &mut impl Bus) -> u16 {
        let lo = self.fetch(b);
        u16::from_le_bytes([lo, self.fetch(b)])
    }
    fn push(&mut self, b: &mut impl Bus, v: u16) {
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, (v >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, v as u8);
    }
    fn pop(&mut self, b: &mut impl Bus) -> u16 {
        let lo = b.read(self.sp);
        self.sp = self.sp.wrapping_add(1);
        let hi = b.read(self.sp);
        self.sp = self.sp.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }
    fn get8(&mut self, b: &mut impl Bus, i: u8) -> u8 {
        if i == 6 { b.read(self.rp(2)) } else { self.r[i as usize] }
    }
    fn set8(&mut self, b: &mut impl Bus, i: u8, v: u8) {
        if i == 6 { b.write(self.rp(2), v) } else { self.r[i as usize] = v }
    }

    fn alu(&mut self, op: u8, v: u8) {
        let a = self.r[A];
        let c = self.flag(CF) as u8;
        match op {
            0 | 1 => {
                let c = if op == 1 { c } else { 0 };
                let r = a as u16 + v as u16 + c as u16;
                self.r[A] = r as u8;
                self.flags(r as u8 == 0, false, (a & 15) + (v & 15) + c > 15, r > 255);
            }
            2 | 3 | 7 => {
                let c = if op == 3 { c } else { 0 };
                let r = a.wrapping_sub(v).wrapping_sub(c);
                self.flags(r == 0, true, (a & 15) < (v & 15) + c, (a as u16) < v as u16 + c as u16);
                if op != 7 {
                    self.r[A] = r;
                }
            }
            4 => {
                self.r[A] = a & v;
                self.flags(a & v == 0, false, true, false);
            }
            5 => {
                self.r[A] = a ^ v;
                self.flags(a ^ v == 0, false, false, false);
            }
            _ => {
                self.r[A] = a | v;
                self.flags(a | v == 0, false, false, false);
            }
        }
    }

    /// Rotations et décalages du préfixe CB.
    fn shift(&mut self, op: u8, v: u8) -> u8 {
        let c = self.flag(CF) as u8;
        let (r, out) = match op {
            0 => (v.rotate_left(1), v >> 7),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | c, v >> 7),
            3 => (v >> 1 | c << 7, v & 1),
            4 => (v << 1, v >> 7),
            5 => ((v as i8 >> 1) as u8, v & 1),
            6 => (v.rotate_left(4), 0),
            _ => (v >> 1, v & 1),
        };
        self.flags(r == 0, false, false, out != 0);
        r
    }

    fn sp_plus(&mut self, e: u8) -> u16 {
        let sp = self.sp;
        self.flags(false, false, (sp & 15) + (e as u16 & 15) > 15, (sp & 255) + e as u16 > 255);
        sp.wrapping_add(e as i8 as u16)
    }

    fn daa(&mut self) {
        let mut a = self.r[A];
        let n = self.flag(NF);
        let mut c = self.flag(CF);
        let mut fix = 0;
        if self.flag(HF) || (!n && a & 15 > 9) {
            fix |= 0x06;
        }
        if c || (!n && a > 0x99) {
            fix |= 0x60;
            c = true;
        }
        a = if n { a.wrapping_sub(fix) } else { a.wrapping_add(fix) };
        self.r[A] = a;
        self.flags(a == 0, n, false, c);
    }

    fn interrupt(&mut self, b: &mut impl Bus) {
        self.ime = false;
        b.idle();
        b.idle();
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, (self.pc >> 8) as u8);
        // L'interruption est choisie ici : l'écriture ci-dessus a pu modifier IE.
        let p = b.pending();
        self.sp = self.sp.wrapping_sub(1);
        b.write(self.sp, self.pc as u8);
        b.idle();
        if p == 0 {
            self.pc = 0;
        } else {
            let bit = p.trailing_zeros() as u8;
            b.ack(bit);
            self.pc = 0x40 + bit as u16 * 8;
        }
    }

    /// Exécute une instruction, une interruption ou un cycle de veille.
    pub fn step(&mut self, b: &mut impl Bus) {
        if self.locked {
            return b.idle();
        }
        if self.halted {
            b.idle();
            self.halted = b.pending() == 0;
            return;
        }
        if self.ime && b.pending() != 0 {
            return self.interrupt(b);
        }
        if self.ei_pending {
            self.ei_pending = false;
            self.ime = true;
        }
        let op = self.fetch(b);
        self.execute(b, op);
    }

    fn execute(&mut self, b: &mut impl Bus, op: u8) {
        let (x, y, z) = (op >> 6, op >> 3 & 7, op & 7);
        let (p, q) = ((y >> 1) as usize, y & 1);
        match (x, z) {
            (0, 0) => match y {
                0 => {}
                1 => {
                    let a = self.fetch16(b);
                    b.write(a, self.sp as u8);
                    b.write(a.wrapping_add(1), (self.sp >> 8) as u8);
                }
                2 => {
                    self.fetch(b);
                    b.stop();
                }
                _ => {
                    let e = self.fetch(b) as i8;
                    if y == 3 || self.cond(y) {
                        b.idle();
                        self.pc = self.pc.wrapping_add(e as u16);
                    }
                }
            },
            (0, 1) if q == 0 => {
                let v = self.fetch16(b);
                self.set_rp(p, v);
            }
            (0, 1) => {
                let (h, v) = (self.rp(2), self.rp(p));
                b.idle();
                let zf = self.flag(ZF);
                self.flags(zf, false, (h & 0xFFF) + (v & 0xFFF) > 0xFFF, h as u32 + v as u32 > 0xFFFF);
                self.set_rp(2, h.wrapping_add(v));
            }
            (0, 2) => {
                let a = self.rp(p.min(2));
                match p {
                    2 => self.set_rp(2, a.wrapping_add(1)),
                    3 => self.set_rp(2, a.wrapping_sub(1)),
                    _ => {}
                }
                if q == 0 { b.write(a, self.r[A]) } else { self.r[A] = b.read(a) }
            }
            (0, 3) => {
                b.idle();
                let v = self.rp(p);
                self.set_rp(p, if q == 0 { v.wrapping_add(1) } else { v.wrapping_sub(1) });
            }
            (0, 4) => {
                let v = self.get8(b, y).wrapping_add(1);
                let c = self.flag(CF);
                self.flags(v == 0, false, v & 15 == 0, c);
                self.set8(b, y, v);
            }
            (0, 5) => {
                let v = self.get8(b, y).wrapping_sub(1);
                let c = self.flag(CF);
                self.flags(v == 0, true, v & 15 == 15, c);
                self.set8(b, y, v);
            }
            (0, 6) => {
                let v = self.fetch(b);
                self.set8(b, y, v);
            }
            (0, _) => match y {
                0..=3 => {
                    self.r[A] = self.shift(y, self.r[A]);
                    self.r[F] &= !ZF;
                }
                4 => self.daa(),
                5 => {
                    self.r[A] = !self.r[A];
                    self.r[F] |= NF | HF;
                }
                6 => self.r[F] = self.r[F] & ZF | CF,
                _ => self.r[F] = (self.r[F] & (ZF | CF)) ^ CF,
            },
            (1, _) if op == 0x76 => {
                if !self.ime && b.pending() != 0 {
                    self.halt_bug = true;
                } else {
                    self.halted = true;
                }
            }
            (1, _) => {
                let v = self.get8(b, z);
                self.set8(b, y, v);
            }
            (2, _) => {
                let v = self.get8(b, z);
                self.alu(y, v);
            }
            (_, 0) => match y {
                0..=3 => {
                    b.idle();
                    if self.cond(y) {
                        self.pc = self.pop(b);
                        b.idle();
                    }
                }
                4 => {
                    let n = self.fetch(b);
                    b.write(0xFF00 | n as u16, self.r[A]);
                }
                5 => {
                    let e = self.fetch(b);
                    b.idle();
                    b.idle();
                    self.sp = self.sp_plus(e);
                }
                6 => {
                    let n = self.fetch(b);
                    self.r[A] = b.read(0xFF00 | n as u16);
                }
                _ => {
                    let e = self.fetch(b);
                    b.idle();
                    let v = self.sp_plus(e);
                    self.set_rp(2, v);
                }
            },
            (_, 1) if q == 0 => {
                let v = self.pop(b);
                if p == 3 { self.set_af(v) } else { self.set_rp(p, v) }
            }
            (_, 1) => match p {
                0 | 1 => {
                    self.pc = self.pop(b);
                    b.idle();
                    self.ime |= p == 1;
                }
                2 => self.pc = self.rp(2),
                _ => {
                    b.idle();
                    self.sp = self.rp(2);
                }
            },
            (_, 2) => match y {
                4 => b.write(0xFF00 | self.r[1] as u16, self.r[A]),
                6 => self.r[A] = b.read(0xFF00 | self.r[1] as u16),
                _ => {
                    let a = self.fetch16(b);
                    match y {
                        5 => b.write(a, self.r[A]),
                        7 => self.r[A] = b.read(a),
                        _ if self.cond(y) => {
                            b.idle();
                            self.pc = a;
                        }
                        _ => {}
                    }
                }
            },
            (_, 3) => match y {
                0 => {
                    self.pc = self.fetch16(b);
                    b.idle();
                }
                1 => self.prefix_cb(b),
                6 => {
                    self.ime = false;
                    self.ei_pending = false;
                }
                7 => self.ei_pending = !self.ime,
                _ => self.locked = true,
            },
            (_, 4) if y < 4 => {
                let a = self.fetch16(b);
                if self.cond(y) {
                    b.idle();
                    self.push(b, self.pc);
                    self.pc = a;
                }
            }
            (_, 5) if q == 0 => {
                b.idle();
                let v = if p == 3 { self.af() } else { self.rp(p) };
                self.push(b, v);
            }
            (_, 5) if p == 0 => {
                let a = self.fetch16(b);
                b.idle();
                self.push(b, self.pc);
                self.pc = a;
            }
            (_, 6) => {
                let v = self.fetch(b);
                self.alu(y, v);
            }
            (_, 7) => {
                b.idle();
                self.push(b, self.pc);
                self.pc = y as u16 * 8;
            }
            _ => self.locked = true,
        }
    }

    fn prefix_cb(&mut self, b: &mut impl Bus) {
        let op = self.fetch(b);
        let (x, y, z) = (op >> 6, op >> 3 & 7, op & 7);
        let v = self.get8(b, z);
        let r = match x {
            0 => self.shift(y, v),
            1 => {
                let c = self.flag(CF);
                return self.flags(v >> y & 1 == 0, false, true, c);
            }
            2 => v & !(1 << y),
            _ => v | 1 << y,
        };
        self.set8(b, z, r);
    }
}
