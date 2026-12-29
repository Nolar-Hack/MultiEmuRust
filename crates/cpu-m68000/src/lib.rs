//! Processeur Motorola 68000, cadencé par le bus.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub trait Bus {
    /// Cycles internes, sans accès mémoire.
    fn idle(&mut self, clocks: u32);
    /// Cycles qui précèdent un accès mémoire.
    fn wait(&mut self, clocks: u32);
    /// `upper` : octet d'adresse paire (bits 8 à 15) ; `lower` : octet d'adresse impaire.
    fn read(&mut self, upper: bool, lower: bool, addr: u32) -> u16;
    fn write(&mut self, upper: bool, lower: bool, addr: u32, v: u16);
    /// Le bus peut-il garder la main entre la lecture et l'écriture de TAS ?
    fn lockable(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size { Byte, Word, Long }
use Size::*;

impl Size {
    fn of(bits: u16) -> Option<Size> {
        [Some(Byte), Some(Word), Some(Long), None][bits as usize & 3]
    }
    fn bytes(self) -> u32 {
        1 << self as u32
    }
    fn mask(self) -> u32 {
        [0xFF, 0xFFFF, 0xFFFF_FFFF][self as usize]
    }
    fn msb(self) -> u32 {
        [0x80, 0x8000, 0x8000_0000][self as usize]
    }
    fn clip(self, v: u32) -> u32 {
        v & self.mask()
    }
    fn sign(self, v: u32) -> u32 {
        match self {
            Byte => v as i8 as u32,
            Word => v as i16 as u32,
            Long => v,
        }
    }
}

const DREG: u8 = 0;
const AREG: u8 = 1;
const IND: u8 = 2;
const INC: u8 = 3;
const DEC: u8 = 4;
const DISP: u8 = 5;
const INDEX: u8 = 6;
const ABSW: u8 = 7;
const ABSL: u8 = 8;
const PCDISP: u8 = 9;
const PCINDEX: u8 = 10;
const IMM: u8 = 11;

/// Modes d'adressage acceptés par chaque famille d'instructions.
const ALL: u16 = 0xFFF;
const DATA: u16 = ALL & !(1 << AREG);
const ALT: u16 = 0x1FF;
const DATA_ALT: u16 = ALT & !(1 << AREG);
const MEM_ALT: u16 = DATA_ALT & !(1 << DREG);
const CONTROL: u16 = 1 << IND | 1 << DISP | 1 << INDEX | 1 << ABSW | 1 << ABSL | 1 << PCDISP | 1 << PCINDEX;

struct Ea {
    mode: u8,
    reg: usize,
    /// Adresse, ou valeur pour un registre ou une constante, une fois calculée.
    at: Option<u32>,
}
impl Ea {
    fn new(mode: u8, reg: u16) -> Self {
        Self { mode, reg: reg as usize & 7, at: None }
    }
}

#[derive(Clone, Copy)]
enum Shift { Asl, Asr, Lsl, Lsr, Roxl, Roxr, Rol, Ror }

#[derive(Default)]
pub struct M68000 {
    pub d: [u32; 8],
    pub a: [u32; 8],
    /// L'autre pointeur de pile : celui du mode inactif.
    pub sp: u32,
    pub pc: u32,
    pub c: bool,
    pub v: bool,
    pub z: bool,
    pub n: bool,
    pub x: bool,
    /// Niveau d'interruption masqué.
    pub i: u8,
    pub s: bool,
    pub t: bool,
    irc: u16,
    ir: u16,
    /// Mot de l'instruction en cours : ce que lit le bus quand rien ne répond.
    pub ird: u16,
    pub stopped: bool,
}
persist!(M68000 { d, a, sp, pc, c, v, z, n, x, i, s, t, irc, ir, ird, stopped });

impl M68000 {
    pub fn new() -> Self {
        Self { i: 7, s: true, irc: 0x4E71, ir: 0x4E71, ird: 0x4E71, ..Self::default() }
    }

    /// Broche RESET : pile et adresse de départ sont au début de la mémoire.
    pub fn reset(&mut self, b: &mut impl Bus) {
        *self = Self::new();
        self.a[7] = self.load(b, Long, 0);
        self.pc = self.load(b, Long, 4);
        self.prefetch(b);
        self.prefetch(b);
    }

    /// Les deux mots préchargés : l'instruction à venir et le suivant.
    pub fn queue(&self) -> [u16; 2] {
        [self.ir, self.irc]
    }
    pub fn set_queue(&mut self, q: [u16; 2]) {
        [self.ir, self.irc] = q;
    }

    pub fn sr(&self) -> u16 {
        self.ccr() | (self.i as u16) << 8 | (self.s as u16) << 13 | (self.t as u16) << 15
    }
    fn ccr(&self) -> u16 {
        self.c as u16 | (self.v as u16) << 1 | (self.z as u16) << 2 | (self.n as u16) << 3 | (self.x as u16) << 4
    }
    fn set_ccr(&mut self, v: u16) {
        (self.c, self.v, self.z, self.n, self.x) = (v & 1 != 0, v & 2 != 0, v & 4 != 0, v & 8 != 0, v & 16 != 0);
    }
    pub fn set_sr(&mut self, v: u16) {
        self.set_ccr(v);
        if (v >> 13 & 1 != 0) != self.s {
            std::mem::swap(&mut self.a[7], &mut self.sp);
        }
        (self.i, self.s, self.t) = ((v >> 8 & 7) as u8, v >> 13 & 1 != 0, v >> 15 & 1 != 0);
    }

    // ---- Mémoire

    fn load(&mut self, b: &mut impl Bus, size: Size, a: u32) -> u32 {
        b.wait(4);
        match size {
            Byte if a & 1 != 0 => b.read(false, true, a & 0xFF_FFFE) as u32 & 0xFF,
            Byte => b.read(true, false, a & 0xFF_FFFE) as u32 >> 8,
            Word => b.read(true, true, a & 0xFF_FFFE) as u32,
            Long => {
                let hi = b.read(true, true, a & 0xFF_FFFE) as u32;
                b.wait(4);
                hi << 16 | b.read(true, true, a.wrapping_add(2) & 0xFF_FFFE) as u32
            }
        }
    }
    /// `reverse` : un mot long part par sa moitié basse.
    fn store(&mut self, b: &mut impl Bus, size: Size, a: u32, v: u32, reverse: bool) {
        b.wait(4);
        match size {
            Byte => {
                let v = v as u8 as u16;
                b.write(a & 1 == 0, a & 1 != 0, a & 0xFF_FFFE, v << 8 | v);
            }
            Word => b.write(true, true, a & 0xFF_FFFE, v as u16),
            Long => {
                let hi = (a & 0xFF_FFFE, (v >> 16) as u16);
                let lo = (a.wrapping_add(2) & 0xFF_FFFE, v as u16);
                let (first, second) = if reverse { (lo, hi) } else { (hi, lo) };
                b.write(true, true, first.0, first.1);
                b.wait(4);
                b.write(true, true, second.0, second.1);
            }
        }
    }

    fn prefetch(&mut self, b: &mut impl Bus) -> u16 {
        b.wait(4);
        self.ir = self.irc;
        self.irc = b.read(true, true, self.pc & 0xFF_FFFE);
        self.pc = self.pc.wrapping_add(2);
        self.ir
    }
    /// Prend le mot déjà chargé sans en demander un autre, avant un saut.
    fn prefetched(&mut self) -> u16 {
        self.ir = self.irc;
        self.irc = 0;
        self.pc = self.pc.wrapping_add(2);
        self.ir
    }
    fn extension(&mut self, b: &mut impl Bus, size: Size) -> u32 {
        let v = self.prefetch(b) as u32;
        match size {
            Byte => v & 0xFF,
            Word => v,
            Long => v << 16 | self.prefetch(b) as u32,
        }
    }
    fn push(&mut self, b: &mut impl Bus, size: Size, v: u32) {
        self.a[7] = self.a[7].wrapping_sub(size.bytes());
        self.store(b, size, self.a[7], v, true);
    }
    fn pop(&mut self, b: &mut impl Bus, size: Size) -> u32 {
        let v = self.load(b, size, self.a[7]);
        self.a[7] = self.a[7].wrapping_add(size.bytes());
        v
    }

    // ---- Adressage

    fn index(&self, base: u32, ext: u16) -> u32 {
        let r = ext as usize >> 12 & 7;
        let v = if ext & 0x8000 != 0 { self.a[r] } else { self.d[r] };
        let v = if ext & 0x800 != 0 { v } else { v as i16 as u32 };
        base.wrapping_add(v).wrapping_add(ext as i8 as u32)
    }

    /// Destination d'un saut : le préchargement serait perdu, il est évité.
    fn target(&mut self, b: &mut impl Bus, ea: &Ea) -> u32 {
        let base = if ea.mode >= PCDISP { self.pc.wrapping_sub(2) } else { self.a[ea.reg] };
        match ea.mode {
            IND => base,
            DISP | PCDISP => {
                b.idle(2);
                base.wrapping_add(self.prefetched() as i16 as u32)
            }
            INDEX | PCINDEX => {
                b.idle(6);
                let ext = self.prefetched();
                self.index(base, ext)
            }
            ABSW => {
                b.idle(2);
                self.prefetched() as i16 as u32
            }
            _ => {
                let hi = self.prefetch(b) as u32;
                hi << 16 | self.prefetched() as u32
            }
        }
    }

    fn fetch(&mut self, b: &mut impl Bus, size: Size, ea: &mut Ea) -> u32 {
        if let Some(v) = ea.at {
            return v;
        }
        let v = match ea.mode {
            DREG => self.d[ea.reg],
            AREG | IND | INC | DEC => self.a[ea.reg],
            DISP | PCDISP => {
                let base = if ea.mode == DISP { self.a[ea.reg] } else { self.pc.wrapping_sub(2) };
                base.wrapping_add(self.extension(b, Word) as i16 as u32)
            }
            INDEX | PCINDEX => {
                b.idle(2);
                let base = if ea.mode == INDEX { self.a[ea.reg] } else { self.pc.wrapping_sub(2) };
                let ext = self.extension(b, Word) as u16;
                self.index(base, ext)
            }
            ABSW => self.extension(b, Word) as i16 as u32,
            ABSL => self.extension(b, Long),
            _ => self.extension(b, size),
        };
        ea.at = Some(v);
        v
    }

    fn stride(ea: &Ea, size: Size) -> u32 {
        // La pile reste toujours sur une adresse paire.
        if ea.reg == 7 && size == Byte { 2 } else { size.bytes() }
    }

    fn read_ea(&mut self, b: &mut impl Bus, size: Size, ea: &mut Ea) -> u32 {
        self.read_with(b, size, ea, false, false)
    }
    /// `hold` : la même adresse va être réécrite, le registre ne bouge pas encore.
    fn hold_ea(&mut self, b: &mut impl Bus, size: Size, ea: &mut Ea) -> u32 {
        self.read_with(b, size, ea, true, false)
    }
    fn read_with(&mut self, b: &mut impl Bus, size: Size, ea: &mut Ea, hold: bool, fast: bool) -> u32 {
        let at = self.fetch(b, size, ea);
        match ea.mode {
            DREG | IMM => size.clip(at),
            AREG => size.sign(at),
            INC => {
                let v = self.load(b, size, at);
                if !hold {
                    self.a[ea.reg] = at.wrapping_add(Self::stride(ea, size));
                    ea.at = Some(self.a[ea.reg]);
                }
                v
            }
            DEC => {
                if !fast {
                    b.idle(2);
                }
                let at = at.wrapping_sub(Self::stride(ea, size));
                let v = self.load(b, size, at);
                if !hold {
                    self.a[ea.reg] = at;
                    ea.at = Some(at);
                }
                v
            }
            _ => self.load(b, size, at),
        }
    }
    fn write_ea(&mut self, b: &mut impl Bus, size: Size, ea: &mut Ea, v: u32) {
        let at = self.fetch(b, size, ea);
        match ea.mode {
            DREG => self.set_d(size, ea.reg, v),
            AREG => self.a[ea.reg] = size.sign(v),
            INC => {
                self.store(b, size, at, v, false);
                self.a[ea.reg] = at.wrapping_add(Self::stride(ea, size));
                ea.at = Some(self.a[ea.reg]);
            }
            DEC => {
                let at = at.wrapping_sub(Self::stride(ea, size));
                self.store(b, size, at, v, true);
                self.a[ea.reg] = at;
                ea.at = Some(at);
            }
            IMM => {}
            _ => self.store(b, size, at, v, false),
        }
    }
    fn set_d(&mut self, size: Size, r: usize, v: u32) {
        self.d[r] = self.d[r] & !size.mask() | size.clip(v);
    }

    // ---- Calcul

    fn logic(&mut self, size: Size, v: u32) -> u32 {
        (self.c, self.v) = (false, false);
        (self.z, self.n) = (size.clip(v) == 0, v & size.msb() != 0);
        v
    }
    fn add(&mut self, size: Size, s: u32, t: u32, extend: bool) -> u32 {
        let (s, t) = (size.clip(s), size.clip(t));
        let r = t.wrapping_add(s).wrapping_add((extend && self.x) as u32);
        let (carries, over) = (t ^ s ^ r, (t ^ r) & (s ^ r));
        self.c = (carries ^ over) & size.msb() != 0;
        self.v = over & size.msb() != 0;
        self.z = size.clip(r) == 0 && (!extend || self.z);
        self.n = r & size.msb() != 0;
        self.x = self.c;
        size.clip(r)
    }
    fn sub(&mut self, size: Size, s: u32, t: u32, extend: bool) -> u32 {
        let borrow = (extend && self.x) as u32;
        let z = self.z;
        let r = self.compare(size, s, t, borrow);
        self.z &= !extend || z;
        self.x = self.c;
        r
    }
    fn compare(&mut self, size: Size, s: u32, t: u32, borrow: u32) -> u32 {
        let (s, t) = (size.clip(s), size.clip(t));
        let r = t.wrapping_sub(s).wrapping_sub(borrow);
        let (carries, over) = (t ^ s ^ r, (t ^ r) & (s ^ t));
        self.c = (carries ^ over) & size.msb() != 0;
        self.v = over & size.msb() != 0;
        self.z = size.clip(r) == 0;
        self.n = r & size.msb() != 0;
        size.clip(r)
    }
    fn cmp(&mut self, size: Size, s: u32, t: u32) {
        self.compare(size, s, t, 0);
    }

    fn shift(&mut self, op: Shift, size: Size, mut v: u32, count: u32) -> u32 {
        let msb = size.msb();
        let mut carry = matches!(op, Shift::Roxl | Shift::Roxr) && self.x;
        let mut over = false;
        for _ in 0..count {
            let left = matches!(op, Shift::Asl | Shift::Lsl | Shift::Roxl | Shift::Rol);
            let out = v & if left { msb } else { 1 } != 0;
            let fill = match op {
                Shift::Asl | Shift::Lsl | Shift::Lsr => false,
                Shift::Asr => v & msb != 0,
                Shift::Roxl | Shift::Roxr => carry,
                Shift::Rol | Shift::Ror => out,
            };
            let old = v;
            v = if left { size.clip(v << 1) | fill as u32 } else { v >> 1 | if fill { msb } else { 0 } };
            over |= matches!(op, Shift::Asl) && (old ^ v) & msb != 0;
            carry = out;
        }
        self.logic(size, v);
        (self.c, self.v) = (carry, over);
        match op {
            Shift::Rol | Shift::Ror => {}
            Shift::Roxl | Shift::Roxr => self.x = carry,
            _ if count > 0 => self.x = carry,
            _ => {}
        }
        v
    }

    fn abcd(&mut self, s: u32, t: u32) -> u32 {
        let mut r = t + s + self.x as u32;
        let (mut c, mut v) = (false, false);
        if (t ^ s ^ r) & 0x10 != 0 || r & 0x0F >= 0x0A {
            let old = r;
            r += 0x06;
            v |= !old & r & 0x80 != 0;
        }
        if r >= 0xA0 {
            let old = r;
            r += 0x60;
            c = true;
            v |= !old & r & 0x80 != 0;
        }
        self.decimal(r, c, v)
    }
    fn sbcd(&mut self, s: u32, t: u32) -> u32 {
        let mut r = t.wrapping_sub(s).wrapping_sub(self.x as u32);
        let (mut c, mut v) = (false, false);
        let (low, high) = ((t ^ s ^ r) & 0x10 != 0, r & 0x100 != 0);
        if low {
            let old = r;
            r = r.wrapping_sub(0x06);
            c = !old & r & 0x80 != 0;
            v |= old & !r & 0x80 != 0;
        }
        if high {
            let old = r;
            r = r.wrapping_sub(0x60);
            c = true;
            v |= old & !r & 0x80 != 0;
        }
        self.decimal(r, c, v)
    }
    fn decimal(&mut self, r: u32, c: bool, v: bool) -> u32 {
        (self.c, self.v, self.x) = (c, v, c);
        self.z &= r & 0xFF == 0;
        self.n = r & 0x80 != 0;
        r & 0xFF
    }

    fn condition(&self, c: u16) -> bool {
        let r = match c >> 1 & 7 {
            0 => true,
            1 => !self.c && !self.z,
            2 => !self.c,
            3 => !self.z,
            4 => !self.v,
            5 => !self.n,
            6 => self.n == self.v,
            _ => self.n == self.v && !self.z,
        };
        r != (c & 1 != 0)
    }

    // ---- Exceptions

    fn exception(&mut self, b: &mut impl Bus, vector: u32, level: Option<u8>) {
        self.stopped = false;
        b.idle(6);
        let pc = self.pc.wrapping_sub(4);
        let sr = self.sr();
        if !self.s {
            std::mem::swap(&mut self.a[7], &mut self.sp);
        }
        (self.s, self.t) = (true, false);
        self.push(b, Word, pc);
        if let Some(l) = level {
            // Reconnaissance de l'interruption, durée approchée.
            b.idle(18);
            self.i = l;
        }
        self.push(b, Long, (sr as u32) << 16 | pc >> 16);
        self.pc = self.load(b, Long, vector << 2);
        self.prefetch(b);
        if level.is_some() {
            b.idle(2);
        }
        self.prefetch(b);
    }
    /// Interruption de ce niveau, que l'appelant a comparé à `i`.
    pub fn interrupt(&mut self, b: &mut impl Bus, level: u8) {
        self.exception(b, 24 + level as u32, Some(level));
    }
    fn illegal(&mut self, b: &mut impl Bus) {
        let vector = match self.ird >> 12 { 0xA => 10, 0xF => 11, _ => 4 };
        self.exception(b, vector, None);
    }
    fn supervisor(&mut self, b: &mut impl Bus) -> bool {
        if !self.s {
            self.exception(b, 8, None);
            return false;
        }
        true
    }

    // ---- Instructions

    pub fn step(&mut self, b: &mut impl Bus) {
        if self.stopped {
            return b.wait(2);
        }
        self.ird = self.ir;
        if self.execute(b, self.ird).is_none() {
            self.illegal(b);
        }
    }

    /// Adresse effective des 6 bits bas, si ce mode est permis.
    fn ea(op: u16, allowed: u16) -> Option<Ea> {
        Self::ea_of(op >> 3 & 7, op & 7, allowed)
    }
    fn ea_of(mode: u16, reg: u16, allowed: u16) -> Option<Ea> {
        let mode = if mode == 7 { 7 + reg } else { mode };
        (mode < 12 && allowed >> mode & 1 != 0).then(|| Ea::new(mode as u8, reg))
    }

    /// `None` : instruction inconnue, rien n'a été fait.
    fn execute(&mut self, b: &mut impl Bus, op: u16) -> Option<()> {
        let x = op as usize >> 9 & 7;
        let y = op as usize & 7;
        let quick = if x == 0 { 8 } else { x as u32 };
        let opmode = op >> 6 & 7;
        match op >> 12 {
            0 => return self.group0(b, op, x),
            1..=3 => {
                let size = [Byte, Long, Word][(op >> 12) as usize - 1];
                let mut from = Self::ea(op, if size == Byte { DATA } else { ALL })?;
                if opmode == 1 {
                    if size == Byte {
                        return None;
                    }
                    let v = self.read_ea(b, size, &mut from);
                    self.a[x] = size.sign(v);
                    self.prefetch(b);
                    return Some(());
                }
                let mut to = Self::ea_of(opmode, x as u16, DATA_ALT)?;
                let v = self.read_ea(b, size, &mut from);
                self.logic(size, v);
                if to.mode == DEC {
                    self.prefetch(b);
                    self.write_ea(b, size, &mut to, v);
                } else {
                    self.write_ea(b, size, &mut to, v);
                    self.prefetch(b);
                }
            }
            4 => return self.group4(b, op, x, y),
            5 => {
                let Some(size) = Size::of(op >> 6) else {
                    let test = op >> 8 & 15;
                    if op >> 3 & 7 == 1 {
                        self.dbcc(b, test, y);
                        return Some(());
                    }
                    let mut to = Self::ea(op, DATA_ALT)?;
                    self.hold_ea(b, Byte, &mut to);
                    self.prefetch(b);
                    let yes = self.condition(test);
                    self.write_ea(b, Byte, &mut to, if yes { 0xFF } else { 0 });
                    if yes && to.mode == DREG {
                        b.idle(2);
                    }
                    return Some(());
                };
                let minus = op & 0x100 != 0;
                let mut with = Self::ea(op, if size == Byte { DATA_ALT } else { ALT })?;
                if with.mode == AREG {
                    self.prefetch(b);
                    self.a[y] = if minus { self.a[y].wrapping_sub(quick) } else { self.a[y].wrapping_add(quick) };
                    b.idle(4);
                    return Some(());
                }
                let t = self.hold_ea(b, size, &mut with);
                let r = if minus { self.sub(size, quick, t, false) } else { self.add(size, quick, t, false) };
                self.finish(b, size, &mut with, r, 4);
            }
            6 => {
                let (test, disp) = (op >> 8 & 15, op as i8);
                if test > 1 && !self.condition(test) {
                    b.idle(4);
                    if disp == 0 {
                        self.prefetch(b);
                    }
                    self.prefetch(b);
                    return Some(());
                }
                b.idle(2);
                let offset = if disp != 0 { disp as i32 } else { self.prefetched() as i16 as i32 - 2 };
                self.pc = self.pc.wrapping_sub(2);
                if test == 1 {
                    self.push(b, Long, self.pc);
                }
                self.pc = self.pc.wrapping_add(offset as u32);
                self.prefetch(b);
                self.prefetch(b);
            }
            7 => {
                if op & 0x100 != 0 {
                    return None;
                }
                self.d[x] = op as i8 as u32;
                self.logic(Long, self.d[x]);
                self.prefetch(b);
            }
            8 | 0xC => return self.group8c(b, op, x, y),
            9 | 0xD => {
                let minus = op >> 12 == 9;
                if opmode & 3 == 3 {
                    let size = if opmode == 7 { Long } else { Word };
                    let mut from = Self::ea(op, ALL)?;
                    let v = self.read_ea(b, size, &mut from);
                    let s = size.sign(v);
                    self.prefetch(b);
                    self.a[x] = if minus { self.a[x].wrapping_sub(s) } else { self.a[x].wrapping_add(s) };
                    b.idle(if size == Word || matches!(from.mode, DREG | AREG | IMM) { 4 } else { 2 });
                    return Some(());
                }
                let size = Size::of(opmode)?;
                if opmode >= 4 && op >> 3 & 7 <= 1 {
                    let mode = if op & 8 != 0 { DEC } else { DREG };
                    let (mut from, mut with) = (Ea::new(mode, y as u16), Ea::new(mode, x as u16));
                    let s = self.read_ea(b, size, &mut from);
                    let t = self.read_with(b, size, &mut with, true, true);
                    let r = if minus { self.sub(size, s, t, true) } else { self.add(size, s, t, true) };
                    if size == Long && mode == DEC {
                        self.write_ea(b, Word, &mut with, r);
                        self.prefetch(b);
                        self.write_ea(b, Word, &mut with, r >> 16);
                    } else {
                        self.finish(b, size, &mut with, r, 4);
                    }
                } else if opmode >= 4 {
                    let mut with = Self::ea(op, MEM_ALT)?;
                    let t = self.hold_ea(b, size, &mut with);
                    let r = if minus { self.sub(size, self.d[x], t, false) } else { self.add(size, self.d[x], t, false) };
                    self.finish(b, size, &mut with, r, 0);
                } else {
                    let mut from = Self::ea(op, if size == Byte { DATA } else { ALL })?;
                    let s = self.read_ea(b, size, &mut from);
                    let r = if minus { self.sub(size, s, self.d[x], false) } else { self.add(size, s, self.d[x], false) };
                    self.to_data(b, size, x, r, &from);
                }
            }
            0xB => {
                if opmode & 3 == 3 {
                    let size = if opmode == 7 { Long } else { Word };
                    let v = self.read_ea(b, size, &mut Self::ea(op, ALL)?);
                    self.cmp(Long, size.sign(v), self.a[x]);
                    self.prefetch(b);
                    b.idle(2);
                    return Some(());
                }
                let size = Size::of(opmode)?;
                if opmode < 4 {
                    let s = self.read_ea(b, size, &mut Self::ea(op, if size == Byte { DATA } else { ALL })?);
                    self.cmp(size, s, self.d[x]);
                    self.prefetch(b);
                    if size == Long {
                        b.idle(2);
                    }
                } else if op >> 3 & 7 == 1 {
                    let s = self.read_ea(b, size, &mut Ea::new(INC, y as u16));
                    let t = self.read_ea(b, size, &mut Ea::new(INC, x as u16));
                    self.cmp(size, s, t);
                    self.prefetch(b);
                } else {
                    let mut with = Self::ea(op, DATA_ALT)?;
                    let v = self.hold_ea(b, size, &mut with) ^ self.d[x];
                    self.logic(size, v);
                    self.finish(b, size, &mut with, v, 4);
                }
            }
            0xE => {
                const OPS: [Shift; 8] = [Shift::Asr, Shift::Asl, Shift::Lsr, Shift::Lsl, Shift::Roxr, Shift::Roxl, Shift::Ror, Shift::Rol];
                let left = op >> 8 & 1;
                let Some(size) = Size::of(op >> 6) else {
                    if x >= 4 {
                        return None;
                    }
                    let mut with = Self::ea(op, MEM_ALT)?;
                    let v = self.hold_ea(b, Word, &mut with);
                    let r = self.shift(OPS[x << 1 | left as usize], Word, v, 1);
                    self.finish(b, Word, &mut with, r, 0);
                    return Some(());
                };
                let count = if op & 0x20 != 0 { self.d[x] & 63 } else { quick };
                self.prefetch(b);
                b.idle(if size == Long { 4 } else { 2 } + count * 2);
                let r = self.shift(OPS[(op >> 2 & 6 | left) as usize], size, size.clip(self.d[y]), count);
                self.set_d(size, y, r);
            }
            _ => return None,
        }
        Some(())
    }

    /// Fin commune : précharge, écrit, et `long` cycles de plus pour un registre de 32 bits.
    fn finish(&mut self, b: &mut impl Bus, size: Size, with: &mut Ea, v: u32, long: u32) {
        self.prefetch(b);
        self.write_ea(b, size, with, v);
        if size == Long && long > 0 && with.mode <= AREG {
            b.idle(long);
        }
    }
    fn to_data(&mut self, b: &mut impl Bus, size: Size, x: usize, v: u32, from: &Ea) {
        self.prefetch(b);
        self.set_d(size, x, v);
        if size == Long {
            b.idle(if matches!(from.mode, DREG | AREG | IMM) { 4 } else { 2 });
        }
    }

    fn dbcc(&mut self, b: &mut impl Bus, test: u16, y: usize) {
        b.idle(2);
        self.pc = self.pc.wrapping_sub(2);
        if self.condition(test) {
            b.idle(2);
            self.pc = self.pc.wrapping_add(2);
        } else {
            let disp = self.irc as i16 as u32;
            self.pc = self.pc.wrapping_add(disp);
            self.prefetch(b);
            let v = self.d[y] as u16;
            self.set_d(Word, y, v.wrapping_sub(1) as u32);
            if v != 0 {
                self.prefetch(b);
                return;
            }
            self.pc = self.pc.wrapping_sub(disp);
        }
        self.prefetch(b);
        self.prefetch(b);
    }

    fn bit(&mut self, b: &mut impl Bus, op: u16, index: u32, dynamic: bool) -> Option<()> {
        let kind = op >> 6 & 3;
        let allowed = match (kind, dynamic) { (0, true) => DATA, (0, false) => DATA & !(1 << IMM), _ => DATA_ALT };
        let mut with = Self::ea(op, allowed)?;
        let index = if dynamic { index } else { self.extension(b, Word) };
        let size = if with.mode == DREG { Long } else { Byte };
        let index = index & (size.bytes() * 8 - 1);
        let v = if kind == 0 { self.read_ea(b, size, &mut with) } else { self.hold_ea(b, size, &mut with) };
        let m = 1 << index;
        self.z = v & m == 0;
        let late = if index < 16 { 0 } else { 2 };
        match kind {
            0 => {
                self.prefetch(b);
                if size == Long || with.mode == IMM {
                    b.idle(2);
                }
            }
            1 => self.finish(b, size, &mut with, v ^ m, 2 + late),
            2 => self.finish(b, size, &mut with, v & !m, 4 + late),
            _ => self.finish(b, size, &mut with, v | m, 2 + late),
        }
        Some(())
    }

    fn group0(&mut self, b: &mut impl Bus, op: u16, x: usize) -> Option<()> {
        if op & 0x100 != 0 {
            if op >> 3 & 7 != 1 {
                return self.bit(b, op, self.d[x], true);
            }
            // MOVEP
            let size = if op & 0x40 != 0 { Long } else { Word };
            let mut at = self.fetch(b, size, &mut Ea::new(DISP, op));
            let mut shift = size.bytes() * 8;
            while shift > 0 {
                shift -= 8;
                if op & 0x80 != 0 {
                    self.store(b, Byte, at, self.d[x] >> shift, false);
                } else {
                    let v = self.load(b, Byte, at);
                    self.d[x] = self.d[x] & !(0xFF << shift) | v << shift;
                }
                at = at.wrapping_add(2);
            }
            self.prefetch(b);
            return Some(());
        }
        if x == 4 {
            return self.bit(b, op, 0, false);
        }
        if x == 7 {
            return None;
        }
        if matches!(x, 0 | 1 | 5) && matches!(op as u8, 0x3C | 0x7C) {
            let whole = op & 0x40 != 0;
            if whole && !self.supervisor(b) {
                return Some(());
            }
            let v = self.extension(b, Word) as u16;
            let old = if whole { self.sr() } else { self.ccr() };
            let new = match x { 0 => old | v, 1 => old & v, _ => old ^ v };
            if whole { self.set_sr(new) } else { self.set_ccr(new) }
            b.idle(8);
            self.load(b, Word, self.pc);
            self.prefetch(b);
            return Some(());
        }
        let size = Size::of(op >> 6)?;
        let mut with = Self::ea(op, DATA_ALT)?;
        let s = self.extension(b, size);
        if x == 6 {
            let t = self.read_ea(b, size, &mut with);
            self.cmp(size, s, t);
            self.prefetch(b);
            if size == Long && with.mode == DREG {
                b.idle(2);
            }
            return Some(());
        }
        let t = self.hold_ea(b, size, &mut with);
        let r = match x {
            0 => self.logic(size, t | s),
            1 => self.logic(size, t & s),
            2 => self.sub(size, s, t, false),
            3 => self.add(size, s, t, false),
            _ => self.logic(size, t ^ s),
        };
        self.finish(b, size, &mut with, r, 4);
        Some(())
    }

    fn group4(&mut self, b: &mut impl Bus, op: u16, x: usize, y: usize) -> Option<()> {
        if op & 0x1C0 == 0x1C0 {
            let mut from = Self::ea(op, CONTROL)?;
            self.a[x] = self.fetch(b, Long, &mut from);
            if matches!(from.mode, INDEX | PCINDEX) {
                b.idle(2);
            }
            self.prefetch(b);
            return Some(());
        }
        if op & 0x1C0 == 0x180 {
            let mut max = Self::ea(op, DATA)?;
            let s = self.d[x] & 0xFFFF;
            let t = self.read_ea(b, Word, &mut max);
            self.cmp(Word, s, t);
            b.idle(2);
            let bound = self.n || self.v;
            self.cmp(Word, 0, s);
            b.idle(2);
            if !bound {
                b.idle(2);
            }
            if bound || self.n {
                self.prefetched();
                self.exception(b, 6, None);
            } else {
                self.prefetch(b);
            }
            return Some(());
        }
        if op & 0x100 != 0 {
            return None;
        }
        let size = Size::of(op >> 6);
        match (x, size) {
            (0, Some(size)) => {
                let mut with = Self::ea(op, DATA_ALT)?;
                let t = self.hold_ea(b, size, &mut with);
                let r = self.sub(size, t, 0, true);
                self.finish(b, size, &mut with, r, 2);
            }
            (0, None) => {
                let mut to = Self::ea(op, DATA_ALT)?;
                let v = self.sr();
                self.hold_ea(b, Word, &mut to);
                self.prefetch(b);
                self.write_ea(b, Word, &mut to, v as u32);
                if to.mode == DREG {
                    b.idle(2);
                }
            }
            (1, Some(size)) => {
                let mut with = Self::ea(op, DATA_ALT)?;
                self.hold_ea(b, size, &mut with);
                self.logic(size, 0);
                self.finish(b, size, &mut with, 0, 2);
            }
            (2, Some(size)) => {
                let mut with = Self::ea(op, DATA_ALT)?;
                let t = self.hold_ea(b, size, &mut with);
                let r = self.sub(size, t, 0, false);
                self.finish(b, size, &mut with, r, 2);
            }
            (3, Some(size)) => {
                let mut with = Self::ea(op, DATA_ALT)?;
                let v = !self.hold_ea(b, size, &mut with);
                self.logic(size, v);
                self.finish(b, size, &mut with, v, 2);
            }
            (2 | 3, None) => {
                let mut from = Self::ea(op, DATA)?;
                if x == 3 && !self.supervisor(b) {
                    return Some(());
                }
                let v = self.read_ea(b, Word, &mut from) as u16;
                b.idle(4);
                if x == 3 { self.set_sr(v) } else { self.set_ccr(v) }
                b.idle(4);
                self.prefetch(b);
            }
            (4, Some(Byte)) => {
                let mut with = Self::ea(op, DATA_ALT)?;
                let v = self.hold_ea(b, Byte, &mut with);
                let r = self.sbcd(v, 0);
                self.prefetch(b);
                self.write_ea(b, Byte, &mut with, r);
                if with.mode == DREG {
                    b.idle(2);
                }
            }
            (4, Some(Word)) if op >> 3 & 7 == 0 => {
                self.d[y] = self.d[y].rotate_left(16);
                self.logic(Long, self.d[y]);
                self.prefetch(b);
            }
            (4, Some(Word)) => {
                let mut from = Self::ea(op, CONTROL)?;
                let v = self.fetch(b, Long, &mut from);
                if matches!(from.mode, INDEX | PCINDEX) {
                    b.idle(2);
                }
                if matches!(from.mode, ABSW | ABSL) {
                    self.push(b, Long, v);
                    self.prefetch(b);
                } else {
                    self.prefetch(b);
                    self.push(b, Long, v);
                }
            }
            (4, _) if op >> 3 & 7 == 0 => {
                let size = if op & 0x40 != 0 { Long } else { Word };
                let v = if size == Long { self.d[y] as i16 as u32 } else { self.d[y] as i8 as u32 };
                self.prefetch(b);
                self.set_d(size, y, v);
                self.logic(size, v);
            }
            (4, _) => {
                let to = Self::ea(op, CONTROL & ALT | 1 << DEC)?;
                self.movem_store(b, if op & 0x40 != 0 { Long } else { Word }, to);
            }
            (5, None) => {
                if op == 0x4AFC {
                    return None;
                }
                let mut with = Self::ea(op, DATA_ALT)?;
                let v;
                if b.lockable() || with.mode == DREG {
                    v = self.hold_ea(b, Byte, &mut with);
                    if with.mode != DREG {
                        b.idle(2);
                    }
                    self.write_ea(b, Byte, &mut with, v | 0x80);
                } else {
                    // Le bus de certaines consoles perd l'écriture, et des jeux en dépendent.
                    v = self.read_ea(b, Byte, &mut with);
                    b.idle(6);
                }
                self.prefetch(b);
                self.logic(Byte, v);
            }
            (5, Some(size)) => {
                let v = self.read_ea(b, size, &mut Self::ea(op, DATA_ALT)?);
                self.logic(size, v);
                self.prefetch(b);
            }
            (6, Some(Long) | None) => {
                let from = Self::ea(op, CONTROL | 1 << INC)?;
                self.movem_load(b, if op & 0x40 != 0 { Long } else { Word }, from);
            }
            (7, _) => return self.control(b, op, y),
            _ => return None,
        }
        Some(())
    }

    fn movem_store(&mut self, b: &mut impl Bus, size: Size, mut to: Ea) {
        let list = self.extension(b, Word);
        let mut at = self.fetch(b, Long, &mut to);
        let down = to.mode == DEC;
        for n in (0..16usize).filter(|n| list >> n & 1 != 0) {
            // En descendant, les registres se suivent à l'envers : A7 à D0.
            let r = if down { 15 - n } else { n };
            let v = if r < 8 { self.d[r] } else { self.a[r - 8] };
            if down {
                at = at.wrapping_sub(size.bytes());
            }
            self.store(b, size, at, v, down);
            if !down {
                at = at.wrapping_add(size.bytes());
            }
        }
        if down {
            self.a[to.reg] = at;
        }
        self.prefetch(b);
    }
    fn movem_load(&mut self, b: &mut impl Bus, size: Size, mut from: Ea) {
        let list = self.extension(b, Word);
        let mut at = self.fetch(b, Long, &mut from);
        for r in (0..16usize).filter(|r| list >> r & 1 != 0) {
            let v = self.load(b, size, at);
            let v = size.sign(v);
            if r < 8 { self.d[r] = v } else { self.a[r - 8] = v }
            at = at.wrapping_add(size.bytes());
        }
        // La puce lit un mot de trop.
        self.load(b, Word, at);
        if from.mode == INC {
            self.a[from.reg] = at;
        }
        self.prefetch(b);
    }

    fn control(&mut self, b: &mut impl Bus, op: u16, y: usize) -> Option<()> {
        match op & 0xFF {
            0x80..=0xFF => {
                let to = self.target(b, &Self::ea(op, CONTROL)?);
                let back = self.pc.wrapping_sub(2);
                self.pc = to;
                self.prefetch(b);
                if op & 0x40 == 0 {
                    self.push(b, Long, back);
                }
                self.prefetch(b);
            }
            0x40..=0x4F => {
                self.prefetched();
                self.exception(b, 32 + (op as u32 & 15), None);
            }
            0x50..=0x57 => {
                let disp = self.extension(b, Word) as i16 as u32;
                self.push(b, Long, self.a[y]);
                self.a[y] = self.a[7];
                self.a[7] = self.a[7].wrapping_add(disp);
                self.prefetch(b);
            }
            0x58..=0x5F => {
                self.a[7] = self.a[y];
                self.a[y] = self.pop(b, Long);
                self.prefetch(b);
            }
            0x60..=0x6F => {
                if self.supervisor(b) {
                    if op & 8 != 0 { self.a[y] = self.sp } else { self.sp = self.a[y] }
                    self.prefetch(b);
                }
            }
            0x70 => {
                if self.supervisor(b) {
                    b.idle(128);
                    self.prefetch(b);
                }
            }
            0x71 => {
                self.prefetch(b);
            }
            0x72 => {
                if self.supervisor(b) {
                    let sr = self.extension(b, Word) as u16;
                    self.set_sr(sr);
                    self.stopped = true;
                    self.prefetch(b);
                }
            }
            0x73 | 0x75 | 0x77 => {
                let mut sr = None;
                if op != 0x4E75 {
                    if op == 0x4E73 && !self.supervisor(b) {
                        return Some(());
                    }
                    sr = Some(self.pop(b, Word) as u16);
                }
                self.pc = self.pop(b, Long);
                match sr {
                    Some(v) if op == 0x4E73 => self.set_sr(v),
                    Some(v) => self.set_ccr(v),
                    None => {}
                }
                self.prefetch(b);
                self.prefetch(b);
            }
            0x76 => {
                if self.v {
                    self.prefetched();
                    self.exception(b, 7, None);
                } else {
                    self.prefetch(b);
                }
            }
            _ => return None,
        }
        Some(())
    }
    fn group8c(&mut self, b: &mut impl Bus, op: u16, x: usize, y: usize) -> Option<()> {
        let and = op >> 12 == 0xC;
        let opmode = op >> 6 & 7;
        let mode = op >> 3 & 7;
        if opmode & 3 == 3 {
            let mut from = Self::ea(op, DATA)?;
            let s = self.read_ea(b, Word, &mut from);
            match (and, opmode == 7) {
                (true, signed) => self.multiply(b, x, s, signed),
                (false, false) => self.divu(b, x, s << 16),
                (false, true) => self.divs(b, x, s << 16),
            }
            return Some(());
        }
        if opmode == 4 && mode <= 1 {
            let m = if mode == 1 { DEC } else { DREG };
            let (mut from, mut with) = (Ea::new(m, y as u16), Ea::new(m, x as u16));
            let s = self.read_ea(b, Byte, &mut from);
            let t = self.read_with(b, Byte, &mut with, true, true);
            let r = if and { self.abcd(s, t) } else { self.sbcd(s, t) };
            self.prefetch(b);
            self.write_ea(b, Byte, &mut with, r);
            if m == DREG {
                b.idle(2);
            }
            return Some(());
        }
        if and && opmode >= 5 && mode <= 1 {
            match (opmode, mode) {
                (5, 0) => self.d.swap(x, y),
                (5, _) => self.a.swap(x, y),
                (_, 1) => std::mem::swap(&mut self.d[x], &mut self.a[y]),
                _ => return None,
            }
            self.prefetch(b);
            b.idle(2);
            return Some(());
        }
        let size = Size::of(opmode)?;
        let calc = |s: u32, t: u32| if and { s & t } else { s | t };
        if opmode >= 4 {
            let mut with = Self::ea(op, MEM_ALT)?;
            let v = calc(self.hold_ea(b, size, &mut with), self.d[x]);
            self.logic(size, size.clip(v));
            self.finish(b, size, &mut with, v, 0);
        } else {
            let mut from = Self::ea(op, DATA)?;
            let v = calc(self.read_ea(b, size, &mut from), size.clip(self.d[x]));
            self.logic(size, v);
            self.to_data(b, size, x, v, &from);
        }
        Some(())
    }

    fn multiply(&mut self, b: &mut impl Bus, x: usize, s: u32, signed: bool) {
        let t = self.d[x];
        self.prefetch(b);
        // La durée dépend des bits du multiplicateur.
        let (r, ones) = if signed {
            ((s as i16 as i32 * t as i16 as i32) as u32, ((s << 1) as u16 ^ s as u16).count_ones())
        } else {
            (s * (t & 0xFFFF), s.count_ones())
        };
        b.idle(34 + ones * 2);
        self.d[x] = r;
        self.logic(Long, r);
    }

    fn divide_error(&mut self, b: &mut impl Bus) {
        b.idle(4);
        self.prefetched();
        self.exception(b, 5, None);
    }
    fn divide_overflow(&mut self, b: &mut impl Bus, clocks: u32) {
        (self.v, self.z, self.n) = (true, false, true);
        b.idle(clocks);
        self.prefetch(b);
    }
    fn divide_done(&mut self, b: &mut impl Bus, x: usize, rest: u32, q: u16, clocks: u32) {
        (self.v, self.z, self.n) = (false, q == 0, q & 0x8000 != 0);
        b.idle(clocks);
        self.d[x] = rest | q as u32;
        self.prefetch(b);
    }

    fn divu(&mut self, b: &mut impl Bus, x: usize, divisor: u32) {
        let mut n = self.d[x];
        if divisor == 0 {
            return self.divide_error(b);
        }
        self.c = false;
        if n >= divisor {
            return self.divide_overflow(b, 6);
        }
        let mut q = 0u16;
        let mut clocks = 6;
        let mut force = n >> 31 != 0;
        n <<= 1;
        for i in 0..16 {
            let carry = force || n >= divisor;
            if carry {
                n = n.wrapping_sub(divisor);
            }
            q = q << 1 | carry as u16;
            if i < 15 {
                clocks += if !carry { 8 } else if !force { 6 } else { 4 };
                force = n >> 31 != 0;
                n <<= 1;
            }
        }
        self.divide_done(b, x, n, q, clocks + 6);
    }

    fn divs(&mut self, b: &mut impl Bus, x: usize, divisor: u32) {
        let old = self.d[x];
        if divisor == 0 {
            return self.divide_error(b);
        }
        let (dneg, nneg) = (divisor >> 31 != 0, old >> 31 != 0);
        let divisor = if dneg { divisor.wrapping_neg() } else { divisor };
        let mut n = old;
        if nneg {
            n = n.wrapping_neg();
            b.idle(2);
        }
        self.c = false;
        if n >= divisor {
            return self.divide_overflow(b, 12);
        }
        let mut q = 0u16;
        let mut clocks = 24;
        for i in 0..16 {
            n <<= 1;
            let carry = n >= divisor;
            if carry {
                n -= divisor;
            }
            q = q << 1 | carry as u16;
            if i < 15 {
                clocks += if carry { 6 } else { 8 };
            }
        }
        clocks += match (dneg, nneg) { (true, _) => 4, (_, true) => 6, _ => 2 };
        let over = if dneg != nneg {
            q = q.wrapping_neg();
            q != 0 && q & 0x8000 == 0
        } else {
            q & 0x8000 != 0
        };
        if nneg {
            n = n.wrapping_neg();
        }
        if over {
            return self.divide_overflow(b, clocks);
        }
        self.divide_done(b, x, n, q, clocks);
    }
}
