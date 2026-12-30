//! Le processeur principal : un MIPS 32 bits, avec les nombres à virgule. Le calcul vectoriel est
//! dans `vfpu`.

use crate::mem::Mem;
use emu_core::persist;

#[derive(Clone)]
pub struct Regs {
    pub r: [u32; 32],
    pub f: [f32; 32],
    /// Case d'un registre vectoriel : matrice * 4 + colonne + rangée * 32.
    pub v: [f32; 128],
    /// Préfixes S, T, D ; 3 : résultat des comparaisons.
    pub vc: [u32; 16],
    pub hi: u32,
    pub lo: u32,
    pub fcr: u32,
    pub pc: u32,
    pub npc: u32,
}
persist!(Regs { r, f, v, vc, hi, lo, fcr, pc, npc });
impl Default for Regs {
    fn default() -> Self {
        let mut vc = [0; 16];
        (vc[0], vc[1], vc[3], vc[8]) = (0xE4, 0xE4, 0x3F, 0x3F80_0001);
        Self { r: [0; 32], f: [0.0; 32], v: [0.0; 128], vc, hi: 0, lo: 0, fcr: 0, pc: 0, npc: 4 }
    }
}

/// Ce qui arrête le processeur avant la fin de sa tranche.
#[derive(PartialEq, Debug)]
pub enum Stop { Slice, Call(u32), Bad(u32) }

impl Regs {
    pub fn jump(&mut self, a: u32) { (self.pc, self.npc) = (a, a.wrapping_add(4)) }

    /// Au plus `budget` instructions ; rend ce qui l'a arrêté et retire du budget ce qui est fait.
    pub fn run(&mut self, m: &Mem, budget: &mut i64) -> Stop {
        while *budget > 0 {
            *budget -= 1;
            let op = m.r32(self.pc);
            let pc = self.pc;
            self.pc = self.npc;
            self.npc = self.npc.wrapping_add(4);
            if let Some(s) = self.step(m, op, pc) { return s }
        }
        Stop::Slice
    }

    #[inline(always)]
    fn branch(&mut self, pc: u32, op: u32, yes: bool, likely: bool) {
        if yes { self.npc = pc.wrapping_add(4).wrapping_add((op as i16 as i32 as u32) << 2) }
        else if likely { self.jump(pc.wrapping_add(8)) }
    }

    #[inline(always)]
    fn step(&mut self, m: &Mem, op: u32, pc: u32) -> Option<Stop> {
        let (rs, rt, rd) = ((op >> 21 & 31) as usize, (op >> 16 & 31) as usize, (op >> 11 & 31) as usize);
        let imm = op as i16 as i32 as u32;
        macro_rules! set { ($r:expr, $v:expr) => {{ let v = $v; self.r[$r] = v; self.r[0] = 0 }} }
        let (s, t) = (self.r[rs], self.r[rt]);
        let ea = s.wrapping_add(imm);
        match op >> 26 {
            0x00 => {
                let sa = op >> 6 & 31;
                match op & 63 {
                    0x00 => set!(rd, t << sa),
                    0x02 => set!(rd, if rs & 1 != 0 { t.rotate_right(sa) } else { t >> sa }),
                    0x03 => set!(rd, (t as i32 >> sa) as u32),
                    0x04 => set!(rd, t << (s & 31)),
                    0x06 => set!(rd, if sa & 1 != 0 { t.rotate_right(s & 31) } else { t >> (s & 31) }),
                    0x07 => set!(rd, (t as i32 >> (s & 31)) as u32),
                    0x08 => self.npc = s,
                    0x09 => { set!(rd, pc.wrapping_add(8)); self.npc = s }
                    0x0A => if t == 0 { set!(rd, s) },
                    0x0B => if t != 0 { set!(rd, s) },
                    0x0C => return Some(Stop::Call(op >> 6 & 0xF_FFFF)),
                    0x0D | 0x0F => {}
                    0x10 => set!(rd, self.hi),
                    0x11 => self.hi = s,
                    0x12 => set!(rd, self.lo),
                    0x13 => self.lo = s,
                    0x16 => set!(rd, s.leading_zeros()),
                    0x17 => set!(rd, s.leading_ones()),
                    0x18 => self.wide(s as i32 as i64 * t as i32 as i64),
                    0x19 => self.wide((s as u64 * t as u64) as i64),
                    0x1A => (self.lo, self.hi) = if t == 0 { (if (s as i32) < 0 { 1 } else { !0 }, s) } else { ((s as i32).wrapping_div(t as i32) as u32, (s as i32).wrapping_rem(t as i32) as u32) },
                    0x1B => (self.lo, self.hi) = if t == 0 { (!0, s) } else { (s / t, s % t) },
                    0x1C => self.wide(self.both().wrapping_add(s as i32 as i64 * t as i32 as i64)),
                    0x1D => self.wide(self.both().wrapping_add((s as u64 * t as u64) as i64)),
                    0x20 | 0x21 => set!(rd, s.wrapping_add(t)),
                    0x22 | 0x23 => set!(rd, s.wrapping_sub(t)),
                    0x24 => set!(rd, s & t),
                    0x25 => set!(rd, s | t),
                    0x26 => set!(rd, s ^ t),
                    0x27 => set!(rd, !(s | t)),
                    0x2A => set!(rd, ((s as i32) < t as i32) as u32),
                    0x2B => set!(rd, (s < t) as u32),
                    0x2C => set!(rd, (s as i32).max(t as i32) as u32),
                    0x2D => set!(rd, (s as i32).min(t as i32) as u32),
                    0x2E => self.wide(self.both().wrapping_sub(s as i32 as i64 * t as i32 as i64)),
                    0x2F => self.wide(self.both().wrapping_sub((s as u64 * t as u64) as i64)),
                    _ => return Some(Stop::Bad(op)),
                }
            }
            0x01 => {
                let yes = if rt & 1 != 0 { s as i32 >= 0 } else { (s as i32) < 0 };
                if rt & 16 != 0 { self.r[31] = pc.wrapping_add(8) }
                self.branch(pc, op, yes, rt & 2 != 0);
            }
            0x02 => self.npc = pc & 0xF000_0000 | (op & 0x3FF_FFFF) << 2,
            0x03 => { self.r[31] = pc.wrapping_add(8); self.npc = pc & 0xF000_0000 | (op & 0x3FF_FFFF) << 2 }
            0x04 => self.branch(pc, op, s == t, false),
            0x05 => self.branch(pc, op, s != t, false),
            0x06 => self.branch(pc, op, s as i32 <= 0, false),
            0x07 => self.branch(pc, op, s as i32 > 0, false),
            0x14 => self.branch(pc, op, s == t, true),
            0x15 => self.branch(pc, op, s != t, true),
            0x16 => self.branch(pc, op, s as i32 <= 0, true),
            0x17 => self.branch(pc, op, s as i32 > 0, true),
            0x08 | 0x09 => set!(rt, ea),
            0x0A => set!(rt, ((s as i32) < imm as i32) as u32),
            0x0B => set!(rt, (s < imm) as u32),
            0x0C => set!(rt, s & op & 0xFFFF),
            0x0D => set!(rt, s | op & 0xFFFF),
            0x0E => set!(rt, s ^ op & 0xFFFF),
            0x0F => set!(rt, op << 16),
            0x10 | 0x1C | 0x2F => {}
            0x11 => self.fpu(op, pc),
            0x1F => {
                let (pos, size) = (op >> 6 & 31, rd as u32);
                match op & 63 {
                    0x00 => set!(rt, s >> pos & (!0u32 >> (31 - size))),
                    0x04 => { let mask = (!0u32 >> (31 - size.saturating_sub(pos))) << pos; set!(rt, t & !mask | s << pos & mask) }
                    0x20 => match pos {
                        2 => set!(rd, (t & 0xFF00_FF00) >> 8 | (t & 0xFF_00FF) << 8),
                        3 => set!(rd, t.swap_bytes()),
                        16 => set!(rd, t as i8 as u32),
                        20 => set!(rd, t.reverse_bits()),
                        24 => set!(rd, t as i16 as u32),
                        _ => return Some(Stop::Bad(op)),
                    },
                    _ => return Some(Stop::Bad(op)),
                }
            }
            0x20 => set!(rt, m.r8(ea) as i8 as u32),
            0x21 => set!(rt, m.r16(ea) as i16 as u32),
            0x22 => { let (w, k) = (m.r32(ea & !3), (ea & 3) * 8); set!(rt, t & 0xFF_FFFF >> k | w << (24 - k)) }
            0x23 | 0x30 => set!(rt, m.r32(ea)),
            0x24 => set!(rt, m.r8(ea) as u32),
            0x25 => set!(rt, m.r16(ea) as u32),
            0x26 => { let (w, k) = (m.r32(ea & !3), (ea & 3) * 8); set!(rt, t & !(!0u32 >> k) | w >> k) }
            0x28 => m.w8(ea, t as u8),
            0x29 => m.w16(ea, t as u16),
            0x2A => { let k = (ea & 3) * 8; let a = ea & !3; m.w32(a, m.r32(a) & !(!0u32 >> (24 - k)) | t >> (24 - k)) }
            0x2B => m.w32(ea, t),
            0x2E => { let k = (ea & 3) * 8; let a = ea & !3; m.w32(a, m.r32(a) & !(!0u32 << k) | t << k) }
            0x31 => self.f[rt] = f32::from_bits(m.r32(ea)),
            0x38 => { m.w32(ea, t); set!(rt, 1) }
            0x39 => m.w32(ea, self.f[rt].to_bits()),
            _ => return if self.vector(m, op, pc) { None } else { Some(Stop::Bad(op)) },
        }
        None
    }
    fn wide(&mut self, v: i64) { (self.lo, self.hi) = (v as u32, (v >> 32) as u32) }
    fn both(&self) -> i64 { (self.lo as u64 | (self.hi as u64) << 32) as i64 }

    fn fpu(&mut self, op: u32, pc: u32) {
        let (ft, fs, fd) = ((op >> 16 & 31) as usize, (op >> 11 & 31) as usize, (op >> 6 & 31) as usize);
        let (s, t) = (self.f[fs], self.f[ft]);
        match op >> 21 & 31 {
            0 => { self.r[ft] = s.to_bits(); self.r[0] = 0 }
            2 => { self.r[ft] = if fs == 31 { self.fcr } else { 0x3351 }; self.r[0] = 0 }
            4 => self.f[fs] = f32::from_bits(self.r[ft]),
            6 => if fs == 31 { self.fcr = self.r[ft] & 0x181_FFFF },
            8 => { let c = self.fcr >> 23 & 1 != 0; self.branch(pc, op, c == (ft & 1 != 0), ft & 2 != 0) }
            16 => match op & 63 {
                0 => self.f[fd] = s + t,
                1 => self.f[fd] = s - t,
                2 => self.f[fd] = s * t,
                3 => self.f[fd] = s / t,
                4 => self.f[fd] = s.sqrt(),
                5 => self.f[fd] = s.abs(),
                6 => self.f[fd] = s,
                7 => self.f[fd] = -s,
                12 => self.f[fd] = whole(s.round_ties_even()),
                13 => self.f[fd] = whole(s.trunc()),
                14 => self.f[fd] = whole(s.ceil()),
                15 => self.f[fd] = whole(s.floor()),
                36 => self.f[fd] = whole(match self.fcr & 3 { 0 => s.round_ties_even(), 1 => s.trunc(), 2 => s.ceil(), _ => s.floor() }),
                48.. => {
                    let c = op & 4 != 0 && s < t || op & 2 != 0 && s == t || op & 1 != 0 && (s.is_nan() || t.is_nan());
                    self.fcr = self.fcr & !(1 << 23) | (c as u32) << 23;
                }
                _ => {}
            },
            20 => self.f[fd] = s.to_bits() as i32 as f32,
            _ => {}
        }
    }
}

/// Un entier rangé dans un registre à virgule ; ce qui n'est pas un nombre donne le plus grand.
fn whole(v: f32) -> f32 { f32::from_bits(if v.is_nan() { i32::MAX } else { v as i32 } as u32) }

#[cfg(test)]
mod tests {
    use super::*;

    fn play(code: &[u32], set: &[(usize, u32)]) -> (Regs, Mem) {
        let m = Mem::new();
        for (i, w) in code.iter().enumerate() { m.w32(0x0880_0000 + i as u32 * 4, *w) }
        let mut r = Regs::default();
        for (i, v) in set { r.r[*i] = *v }
        r.jump(0x0880_0000);
        let mut n = code.len() as i64;
        assert_eq!(r.run(&m, &mut n), Stop::Slice);
        (r, m)
    }

    #[test]
    fn integers() {
        // ext a0 = v0[4..12] ; ins a1[8..16] = v0
        let (r, _) = play(&[0x7C44_3900, 0x7C45_7A04], &[(2, 0x1234_5678), (5, 0xFFFF_FFFF)]);
        assert_eq!((r.r[4], r.r[5]), (0x67, 0xFFFF_78FF));
        // swr puis swl d'une valeur à cheval, relue par lwr et lwl.
        let (r, m) = play(&[0xB844_0001, 0xA844_0004, 0x9845_0001, 0x8845_0004], &[(2, 0x0881_0000), (4, 0xDEAD_BEEF)]);
        assert_eq!((r.r[5], m.r32(0x0881_0001)), (0xDEAD_BEEF, 0xDEAD_BEEF));
        // Un saut « probable » non pris passe l'instruction qui le suit.
        let (r, _) = play(&[0x5040_0002, 0x2404_0001, 0x2405_0002], &[(2, 1)]);
        assert_eq!((r.r[4], r.r[5]), (0, 2));
    }
}
