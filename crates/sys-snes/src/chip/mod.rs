//! Puces ajoutées dans les cartouches.

pub mod cx4;
pub mod gsu;
pub mod nec;
pub mod sa1;
pub mod sdd1;
pub mod spc7110;

use emu_core::{Persist, StateIo};

/// Mémoires de la cartouche, vues par une puce. Leurs tailles sont des puissances de deux.
pub struct Mem<'a> {
    pub rom: &'a [u8],
    pub ram: &'a mut [u8],
    pub dirty: &'a mut bool,
}
impl Mem<'_> {
    pub fn rom(&self, a: usize) -> u8 {
        self.rom[a & (self.rom.len() - 1)]
    }
    pub fn ram(&self, a: usize) -> u8 {
        self.ram[a & (self.ram.len() - 1)]
    }
    pub fn set(&mut self, a: usize, v: u8) {
        let m = &mut self.ram[a & (self.ram.len() - 1)];
        *self.dirty |= *m != v;
        *m = v;
    }
}

pub enum Chip {
    None,
    Sa1(Box<sa1::Sa1>),
    Gsu(Box<gsu::Gsu>),
    Nec(Box<nec::Nec>),
    Cx4(Box<cx4::Cx4>),
    Sdd1(Box<sdd1::Sdd1>),
    Spc7110(Box<spc7110::Spc7110>),
    Obc1,
}
impl Chip {
    pub fn quick(&self) -> &[u8] { if let Chip::Sa1(c) = self { c.quick() } else { &[] } }
}
impl Persist for Chip {
    fn persist(&mut self, s: &mut StateIo) {
        match self {
            Chip::Sa1(c) => c.persist(s),
            Chip::Gsu(c) => c.persist(s),
            Chip::Nec(c) => c.persist(s),
            Chip::Cx4(c) => c.persist(s),
            Chip::Sdd1(c) => c.persist(s),
            Chip::Spc7110(c) => c.persist(s),
            Chip::None | Chip::Obc1 => {}
        }
    }
}

/// Convertit les cycles de la console en cycles de la puce, sans rien perdre en route.
#[derive(Default)]
pub struct Budget {
    pub left: i64,
    part: u32,
}
emu_core::persist!(Budget { left, part });
impl Budget {
    /// `ratio` : cycles de la puce par cycle de la console, en 1/65536.
    pub fn add(&mut self, clocks: u32, ratio: u32) {
        let t = clocks as u64 * ratio as u64 + (self.part & 0xFFFF) as u64;
        self.part = t as u32 & 0xFFFF;
        self.left = self.left.saturating_add((t >> 16) as i64);
    }
}

/// Octet `i` d'un registre.
pub fn byte(v: u32, i: u32) -> u8 {
    (v >> (i * 8)) as u8
}
pub fn set_byte(r: &mut u32, i: u32, v: u8) {
    *r = *r & !(0xFF << (i * 8)) | (v as u32) << (i * 8);
}

/// OBC1 : une fenêtre sur la table des sprites, dont l'état se déduit de la mémoire.
pub fn obc1(m: &Mem, a: u32) -> (usize, u8) {
    let a = a as usize & 0x1FFF;
    let base = if m.ram(0x1FF5) & 1 != 0 { 0x1800 } else { 0x1C00 };
    let at = m.ram(0x1FF6) as usize & 0x7F;
    match a {
        0x1FF0..=0x1FF3 => (base + at * 4 + (a & 3), 0xFF),
        0x1FF4 => (base + 0x200 + at / 4, 3 << ((at & 3) * 2)),
        _ => (a, 0xFF),
    }
}
pub fn obc1_write(m: &mut Mem, a: u32, v: u8) {
    let (at, mask) = obc1(m, a);
    let v = if mask == 0xFF { v } else { m.ram(at) & !mask | (v & 3) << mask.trailing_zeros() };
    m.set(at, v);
}
