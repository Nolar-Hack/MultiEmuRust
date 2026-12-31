//! Traduit les programmes du coprocesseur en instructions de l'appareil (ARM 64 bits).
//!
//! Les huit calculs d'une instruction vectorielle se font d'un coup. Les instructions rares passent
//! par les fonctions de `rsp.rs`, et celles qui touchent aux puces rendent la main à l'interprète.
//! Les deux avancent du même nombre d'instructions : le jeu ne voit aucune différence.

use crate::ram::Ram;
use crate::rdp::Rdp;
use crate::rsp::{MOVES, Rsp};
use emu_core::zone::Zone;
use std::mem::offset_of;

const SIZE: usize = 16 << 20;
const LONG: usize = 64;

#[repr(C)]
struct Ctx { rsp: *mut Rsp, dmem: *mut u8, n: u64, most: u64, epoch: u64, ram: *const Ram, rdp: *mut Rdp, table: *const u64 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop { Seek, Step, Late }

pub struct Jit {
    code: Zone,
    used: usize,
    leave: usize,
    /// Par adresse : les programmes déjà vus là, le dernier servi en premier.
    known: Vec<Vec<(Vec<u32>, usize)>>,
    /// Où mène un saut vers chaque adresse.
    table: Box<[u64; 1024]>,
    epoch: u32,
}

const RSP: u32 = 19;
const MEM: u32 = 20;
const N: u32 = 21;
const MOST: u32 = 22;
const EPOCH: u32 = 23;
const YES: u32 = 24;
const TO: u32 = 25;
const RAM: u32 = 26;
const RDP: u32 = 27;
const TABLE: u32 = 28;
const ZR: u32 = 31;

const EQ: u32 = 0;
const NE: u32 = 1;
const LO: u32 = 3;
const HI: u32 = 8;
const GE: u32 = 10;
const LT: u32 = 11;
const GT: u32 = 12;
const LE: u32 = 13;

// Rangs, après les 32 registres vectoriels, du total et des drapeaux.
const AH: usize = 32;
const AM: usize = 33;
const AL: usize = 34;
const CO_H: usize = 35;
const CO_L: usize = 36;
const CC_H: usize = 37;
const CC_L: usize = 38;

impl Jit {
    pub fn new() -> Option<Box<Self>> {
        let mut j = Box::new(Self { code: Zone::new(SIZE)?, used: 0, leave: 0, known: vec![vec![]; 1024], table: Box::new([0; 1024]), epoch: 1 });
        j.clear();
        Some(j)
    }
    fn clear(&mut self) {
        for k in &mut self.known { k.clear() }
        let pairs = [(19, 20), (21, 22), (23, 24), (25, 26), (27, 28), (29, 30)];
        let mut a = vec![0xD101_C3FF]; // sub sp, sp, #112
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA900_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.push(0xF900_33E0); // str x0, [sp, #96]
        for (off, to) in [(offset_of!(Ctx, rsp), RSP), (offset_of!(Ctx, dmem), MEM), (offset_of!(Ctx, n), N), (offset_of!(Ctx, most), MOST), (offset_of!(Ctx, epoch), EPOCH), (offset_of!(Ctx, ram), RAM), (offset_of!(Ctx, rdp), RDP), (offset_of!(Ctx, table), TABLE)] {
            a.push(0xF940_0000 | (off as u32 / 8) << 10 | to);
        }
        a.push(0xD61F_0020); // br x1
        // Une adresse encore inconnue : on la note et l'on sort.
        let unknown = a.len();
        a.extend([0xB900_0000 | (offset_of!(Rsp, pc) as u32 / 4) << 10 | RSP << 5 | TO, 0x1100_1000 | TO << 5 | 10, 0x121E_2400 | 10 << 5 | 10, 0xB900_0000 | (offset_of!(Rsp, next) as u32 / 4) << 10 | RSP << 5 | 10, 0x5280_0009]);
        self.leave = a.len();
        a.extend([0xF940_33E0, 0xF900_0000 | (offset_of!(Ctx, n) as u32 / 8) << 10 | N, 0x2A09_03E0]);
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA940_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.extend([0x9101_C3FF, 0xD65F_03C0]);
        self.code.write(0, &a);
        self.used = a.len();
        // SAFETY : dans la zone.
        self.table.fill(unsafe { self.code.code.add(unknown) } as u64);
    }
    /// Le programme a peut-être changé.
    pub fn doubt(&mut self) { self.epoch = self.epoch.wrapping_add(1) }

    fn find(&mut self, imem: &[u32; 0x400], how: &[u8; 0x400], k: usize) -> *const u32 {
        if (self.used + 0x8000) * 4 > SIZE { self.clear() }
        let entry = if let Some(n) = self.known[k].iter().position(|(w, _)| imem[k..k + w.len()] == **w) {
            let b = self.known[k].remove(n);
            let entry = b.1;
            self.known[k].insert(0, b);
            // SAFETY : le mot juste avant l'entrée date le bloc.
            unsafe { self.code.code.add(entry - 1).write_volatile(self.epoch) }
            entry
        } else {
            let mut t = Trans { a: vec![self.epoch], base: self.used, leave: self.leave, x: Keep::new(&XS, 32), v: Keep::new(&VS, 40), later: vec![], done: 0, pc: k as u32 * 4 };
            let n = t.block(&imem[k..], &how[k..]);
            self.code.write(self.used, &t.a);
            let entry = self.used + 1;
            self.used += t.a.len();
            self.known[k].truncate(15);
            self.known[k].insert(0, (imem[k..k + n].to_vec(), entry));
            entry
        };
        // SAFETY : dans la zone.
        let p = unsafe { self.code.code.add(entry) };
        self.table[k] = p as u64;
        p
    }

    pub fn go(&mut self, me: &mut Rsp, ram: &Ram, rdp: &mut Rdp, n: &mut u32, most: u32) -> Stop {
        let entry = self.find(&me.imem, &me.how, me.pc as usize >> 2 & 0x3FF);
        let mut c = Ctx { dmem: me.dmem.as_mut_ptr(), rsp: me, n: *n as u64, most: most as u64, epoch: self.epoch as u64, ram, rdp, table: self.table.as_ptr() };
        // SAFETY : code écrit par nous ; il ne touche qu'à `Rsp` et à sa mémoire interne, ou passe par les fonctions de l'interprète.
        let why = unsafe {
            let f: extern "C" fn(*mut Ctx, *const u32) -> u32 = std::mem::transmute(self.code.code);
            f(&mut c, entry)
        };
        *n = c.n as u32;
        match why { 0 => Stop::Seek, 1 => Stop::Step, _ => Stop::Late }
    }
}

/// Registres du coprocesseur gardés dans ceux de l'appareil le temps d'un bloc.
struct Keep { host: Vec<Option<u8>>, dirty: u64, age: Vec<u32>, tick: u32, held: u32, regs: &'static [u32] }
const XS: [u32; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15];
const VS: [u32; 16] = [16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31];
impl Keep {
    fn new(regs: &'static [u32], n: usize) -> Self { Self { host: vec![None; n], dirty: 0, age: vec![0; regs.len()], tick: 0, held: 0, regs } }
    /// La place de ce registre, celui à ranger d'abord, et s'il faut le lire.
    fn place(&mut self, r: usize) -> (u32, Option<(usize, u32)>, bool) {
        self.tick += 1;
        if let Some(k) = self.host[r] { let k = k as usize; self.age[k] = self.tick; self.held |= 1 << k; return (self.regs[k], None, false) }
        let all = 0..self.regs.len();
        let free = all.clone().find(|k| !self.host.contains(&Some(*k as u8)) && self.held >> k & 1 == 0);
        let k = free.unwrap_or_else(|| all.filter(|k| self.held >> k & 1 == 0).min_by_key(|k| self.age[*k]).unwrap());
        let mut old = None;
        if let Some(o) = self.host.iter().position(|h| *h == Some(k as u8)) {
            if self.dirty >> o & 1 != 0 { old = Some((o, self.regs[k])); self.dirty &= !(1 << o) }
            self.host[o] = None;
        }
        self.host[r] = Some(k as u8);
        (self.age[k], self.held) = (self.tick, self.held | 1 << k);
        (self.regs[k], old, true)
    }
    fn unsaved(&self) -> impl Iterator<Item = (usize, u32)> + '_ { self.host.iter().enumerate().filter(|(r, _)| self.dirty >> r & 1 != 0).map(|(r, h)| (r, self.regs[h.unwrap() as usize])) }
}
fn x_at(r: usize) -> u32 { (offset_of!(Rsp, r) as u32 / 4 + r as u32) << 10 | RSP << 5 }
fn v_at(r: usize) -> u32 { (offset_of!(Rsp, v) as u32 / 16 + r as u32) << 10 | RSP << 5 }
const _: () = assert!(offset_of!(Rsp, v) % 16 == 0 && offset_of!(Rsp, ah) == offset_of!(Rsp, v) + 512 && offset_of!(Rsp, co_h) == offset_of!(Rsp, ah) + 48 && offset_of!(Rsp, cc_l) == offset_of!(Rsp, co_h) + 48);

struct Later { at: usize, save: Vec<u32>, pc: u32, done: u32, slot: Option<Next> }
#[derive(Clone, Copy)]
enum Next { Fixed(u32), Either(u32, u32), Register }

struct Trans { a: Vec<u32>, base: usize, leave: usize, x: Keep, v: Keep, later: Vec<Later>, done: u32, pc: u32 }

// Calculs sur huit voies, `op | m << 16 | n << 5 | d`.
const SMULL: u32 = 0x0E60_C000;
const UMULL: u32 = 0x2E60_C000;
const SMLAL: u32 = 0x0E60_8000;
const SADDL: u32 = 0x0E60_0000;
const SSUBL: u32 = 0x0E60_2000;
const SADDW: u32 = 0x0E60_1000;
const SSUBW: u32 = 0x0E60_3000;
/// Même chose pour les quatre voies du haut.
const UPPER: u32 = 0x4000_0000;
const UZP1: u32 = 0x4E40_1800;
const UZP2: u32 = 0x4E40_5800;
const ZIP1: u32 = 0x4E40_3800;
const ZIP2: u32 = 0x4E40_7800;
const TRN1: u32 = 0x4E40_2800;
const TRN2: u32 = 0x4E40_6800;
const AND: u32 = 0x4E20_1C00;
const BIC: u32 = 0x4E60_1C00;
const ORR: u32 = 0x4EA0_1C00;
const EOR: u32 = 0x6E20_1C00;
const BSL: u32 = 0x6E60_1C00;
const NOT: u32 = 0x6E20_5800;
const ADD: u32 = 0x4E60_8400;
const SUB: u32 = 0x6E60_8400;
const CMHI: u32 = 0x6E60_3400;
const CMGT: u32 = 0x4E60_3400;
const CMEQ: u32 = 0x6E60_8C00;
const ZERO: u32 = 0x4E60_9800;
const SIGN: u32 = 0x4F11_0400;
const SQXTN: u32 = 0x0E61_4800;
const REV16: u32 = 0x4E20_1800;

impl Trans {
    fn put(&mut self, w: u32) { self.a.push(w) }
    fn op(&mut self, op: u32, d: u32, n: u32, m: u32) { self.put(op | m << 16 | n << 5 | d) }

    // --- Registres ---

    fn get(&mut self, r: u32) -> u32 {
        if r == 0 { return ZR }
        let (k, old, read) = self.x.place(r as usize);
        if let Some((o, k)) = old { self.put(0xB900_0000 | x_at(o) | k) }
        if read { self.put(0xB940_0000 | x_at(r as usize) | k) }
        k
    }
    fn set(&mut self, r: u32) -> u32 {
        if r == 0 { return 16 }
        let (k, old, _) = self.x.place(r as usize);
        if let Some((o, k)) = old { self.put(0xB900_0000 | x_at(o) | k) }
        self.x.dirty |= 1 << r;
        k
    }
    fn vget(&mut self, r: usize) -> u32 {
        let (k, old, read) = self.v.place(r);
        if let Some((o, k)) = old { self.put(0x3D80_0000 | v_at(o) | k) }
        if read { self.put(0x3DC0_0000 | v_at(r) | k) }
        k
    }
    fn vset(&mut self, r: usize) -> u32 {
        let (k, old, _) = self.v.place(r);
        if let Some((o, k)) = old { self.put(0x3D80_0000 | v_at(o) | k) }
        self.v.dirty |= 1 << r;
        k
    }
    /// Lu puis changé.
    fn vmod(&mut self, r: usize) -> u32 { let k = self.vget(r); self.v.dirty |= 1 << r; k }
    fn unsaved(&self) -> Vec<u32> { self.x.unsaved().map(|(r, k)| 0xB900_0000 | x_at(r) | k).chain(self.v.unsaved().map(|(r, k)| 0x3D80_0000 | v_at(r) | k)).collect() }
    fn save(&mut self) { let s = self.unsaved(); self.a.extend(s); (self.x.dirty, self.v.dirty) = (0, 0) }

    // --- Petits outils ---

    fn constant(&mut self, d: u32, v: u32) {
        if v < 0x1_0000 { return self.put(0x5280_0000 | v << 5 | d) }
        if !v < 0x1_0000 { return self.put(0x1280_0000 | !v << 5 | d) }
        self.put(0x52A0_0000 | (v >> 16) << 5 | d);
        if v & 0xFFFF != 0 { self.put(0x7280_0000 | (v & 0xFFFF) << 5 | d) }
    }
    fn cset(&mut self, d: u32, c: u32) { self.put(0x1A9F_07E0 | (c ^ 1) << 12 | d) }
    fn add_imm(&mut self, d: u32, n: u32, imm: i32) {
        if n == ZR { return self.constant(d, imm as u32) }
        match imm {
            0..=4095 => self.put(0x1100_0000 | (imm as u32) << 10 | n << 5 | d),
            -4095..0 => self.put(0x5100_0000 | (-imm as u32) << 10 | n << 5 | d),
            _ => { self.constant(9, imm as u32); self.op(0x0B00_0000, d, n, 9) }
        }
    }
    fn spend(&mut self, n: u32) { if n > 0 { self.put(0x9100_0000 | n << 10 | N << 5 | N) } }
    fn leave(&mut self, why: u32) {
        self.put(0x5280_0000 | why << 5 | 9);
        let by = self.leave as i64 - (self.base + self.a.len()) as i64;
        self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
    }
    fn field(&mut self, off: usize, x: u32) { self.put(0xB900_0000 | (off as u32 / 4) << 10 | RSP << 5 | x) }
    fn set_pc(&mut self, pc: u32) {
        self.constant(10, pc & 0xFFC);
        self.field(offset_of!(Rsp, pc), 10);
        self.constant(10, (pc + 4) & 0xFFC);
        self.field(offset_of!(Rsp, next), 10);
    }
    /// L'état entre un saut et l'instruction qui le suit, à `self.pc`.
    fn pending(&mut self, n: Next) {
        self.constant(10, self.pc & 0xFFC);
        self.field(offset_of!(Rsp, pc), 10);
        match n {
            Next::Fixed(t) => self.constant(TO, t),
            Next::Register => {}
            Next::Either(t, f) => {
                (self.constant(TO, t), self.constant(10, f));
                self.put(0x7100_001F | YES << 5);
                self.op(0x1A80_0000 | NE << 12, TO, TO, 10);
            }
        }
        self.field(offset_of!(Rsp, next), TO);
    }
    fn onward(&mut self, to: u32) {
        self.constant(TO, to & 0xFFC);
        self.put(0xF940_0000 | (to >> 2 & 0x3FF) << 10 | TABLE << 5 | 9);
        self.put(0xD61F_0120); // br x9
    }
    fn bail(&mut self, cond: u32, slot: Option<Next>) {
        self.later.push(Later { at: self.a.len(), save: self.unsaved(), pc: self.pc, done: self.done, slot });
        self.put(0x5400_0000 | cond);
    }
    /// Passe par la fonction de l'interprète.
    fn call(&mut self, i: u32, how: u8) {
        self.save();
        (self.x.host.fill(None), self.v.host.fill(None));
        self.put(0xAA00_03E0 | RSP << 16);
        self.constant(1, i);
        self.put(0xAA00_03E0 | RAM << 16 | 2);
        self.put(0xAA00_03E0 | RDP << 16 | 3);
        let f = MOVES[how as usize] as usize as u64;
        self.put(0xD280_0000 | (f as u32 & 0xFFFF) << 5 | 9);
        for k in 1..4 { self.put(0xF280_0000 | k << 21 | (f >> (k * 16)) as u32 % 0x1_0000 << 5 | 9) }
        self.put(0xD63F_0120); // blr x9
    }

    // --- Bloc ---

    fn block(&mut self, code: &[u32], how: &[u8]) -> usize {
        let start = self.pc;
        self.put(0x18FF_FFE0 | 9); // ldr w9, [pc, #-4]
        self.op(0x6B00_0000, ZR, 9, EPOCH);
        let old = self.a.len();
        self.put(0x5400_0000 | NE);
        let time = self.a.len();
        (self.put(0), self.op(0xEB00_0000, ZR, 9, MOST));
        let late = self.a.len();
        self.put(0x5400_0000 | HI);
        let mut n = 0;
        loop {
            (self.x.held, self.v.held) = (0, 0);
            if n >= code.len() || n >= LONG {
                self.save();
                self.spend(self.done);
                self.onward(self.pc);
                break;
            }
            let i = code[n];
            if n + 1 < code.len() && let Some(to) = self.fork(i) {
                n += 2;
                let at = self.pc;
                self.done += 1;
                self.pc += 4;
                (self.x.held, self.v.held) = (0, 0);
                if self.plain(code[n - 1], how[n - 1], Some(to)) {
                    self.save();
                    self.spend(self.done);
                    match to {
                        Next::Fixed(t) => self.onward(t),
                        Next::Register => {
                            self.put(0xD342_FC00 | TO << 5 | 9); // lsr x9, x25, #2
                            self.put(0xF860_7800 | 9 << 16 | TABLE << 5 | 9); // ldr x9, [x28, x9, lsl #3]
                            self.put(0xD61F_0120);
                        }
                        Next::Either(t, f) => {
                            let k = self.a.len();
                            self.put(0x3400_0000 | YES);
                            self.onward(t);
                            self.a[k] |= ((self.a.len() - k) as u32) << 5;
                            self.onward(f);
                        }
                    }
                } else {
                    self.save();
                    self.spend(self.done);
                    self.pending(to);
                    self.leave(1);
                }
                self.pc = at;
                break;
            }
            let halts = matches!(i >> 26, 1..=7) || i >> 26 == 0 && matches!(i & 63, 8 | 9);
            n += 1;
            if halts || !self.plain(i, how[n - 1], None) {
                self.save();
                self.spend(self.done);
                self.set_pc(self.pc);
                self.leave(1);
                break;
            }
            self.pc += 4;
        }
        // `done` est au plus la longueur du bloc : on ne le commence que s'il tient en entier.
        self.a[time] = 0x9100_0000 | self.done << 10 | N << 5 | 9;
        for (k, why) in [(old, 0), (late, 2)] {
            self.a[k] |= ((self.a.len() - k) as u32) << 5;
            self.set_pc(start);
            self.leave(why);
        }
        for l in std::mem::take(&mut self.later) {
            self.a[l.at] |= ((self.a.len() - l.at) as u32) << 5;
            self.a.extend(l.save);
            self.spend(l.done);
            self.pc = l.pc;
            match l.slot { Some(n) => self.pending(n), None => self.set_pc(l.pc) }
            self.leave(1);
        }
        n
    }

    fn fork(&mut self, i: u32) -> Option<Next> {
        let (rs, rt) = (i >> 21 & 31, i >> 16 & 31);
        let after = (self.pc + 8) & 0xFFC;
        let near = (self.pc + 4).wrapping_add((i as i16 as i32 as u32) << 2) & 0xFFC;
        let far = (i & 0x3FF) << 2;
        let zero = |t: &mut Self, c: u32| { let s = t.get(rs); t.op(0x6B00_0000, ZR, s, ZR); t.cset(YES, c) };
        match i >> 26 {
            0 if matches!(i & 63, 8 | 9) => {
                let s = self.get(rs);
                self.put(0x121E_2400 | s << 5 | TO); // and w25, ws, #0xffc
                if i & 63 == 9 { let d = self.set(i >> 11 & 31); self.constant(d, after) }
                return Some(Next::Register);
            }
            1 => { zero(self, if rt & 1 != 0 { GE } else { LT }); if rt & 16 != 0 { let d = self.set(31); self.constant(d, after) } }
            2 => return Some(Next::Fixed(far)),
            3 => { let d = self.set(31); self.constant(d, after); return Some(Next::Fixed(far)) }
            4 | 5 => { let (s, t) = (self.get(rs), self.get(rt)); self.op(0x6B00_0000, ZR, s, t); self.cset(YES, if i >> 26 == 4 { EQ } else { NE }) }
            6 => zero(self, LE),
            7 => zero(self, GT),
            _ => return None,
        }
        Some(Next::Either(near, after))
    }

    /// L'adresse dans la mémoire interne, dans w9 ; il faut pouvoir y lire `size` octets d'affilée.
    fn address(&mut self, rs: u32, imm: i32, size: u32, slot: Option<Next>) {
        let s = self.get(rs);
        self.add_imm(9, s, imm);
        self.put(0x1200_2C00 | 9 << 5 | 9);
        if size > 1 { self.put(0x7100_001F | (0x1000 - size) << 10 | 9 << 5); self.bail(HI, slot) }
    }

    /// Traduit une instruction sans saut ; faux si elle est pour l'interprète.
    fn plain(&mut self, i: u32, how: u8, slot: Option<Next>) -> bool {
        let (rs, rt, rd, sa) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let imm = i as i16 as i32;
        match i >> 26 {
            0 => match i & 63 {
                8 | 9 | 13 => return false,
                0 | 2 | 3 => {
                    if i == 0 { self.done += 1; return true }
                    let (t, d) = (self.get(rt), self.set(rd));
                    self.put(match i & 63 { 0 => 0x5300_0000 | (32 - sa & 31) << 16 | (31 - sa) << 10, 2 => 0x5300_7C00 | sa << 16, _ => 0x1300_7C00 | sa << 16 } | t << 5 | d);
                }
                4 | 6 | 7 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.op(match i & 63 { 4 => 0x1AC0_2000, 6 => 0x1AC0_2400, _ => 0x1AC0_2800 }, d, t, s) }
                32..=38 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.op([0x0B00_0000, 0x0B00_0000, 0x4B00_0000, 0x4B00_0000, 0x0A00_0000, 0x2A00_0000, 0x4A00_0000][(i & 63) as usize - 32], d, s, t) }
                39 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.op(0x2A00_0000, 9, s, t); self.op(0x2A20_0000, d, ZR, 9) }
                42 | 43 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.op(0x6B00_0000, ZR, s, t); self.cset(d, if i & 63 == 42 { LT } else { LO }) }
                _ => {}
            },
            1..=7 | 16 | 17 => return false,
            8 | 9 => { let (s, d) = (self.get(rs), self.set(rt)); self.add_imm(d, s, imm) }
            10 | 11 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, imm as u32); self.op(0x6B00_0000, ZR, s, 9); self.cset(d, if i >> 26 == 10 { LT } else { LO }) }
            12..=14 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, i & 0xFFFF); self.op([0x0A00_0000, 0x2A00_0000, 0x4A00_0000][(i >> 26) as usize - 12], d, s, 9) }
            15 => { let d = self.set(rt); self.constant(d, i << 16) }
            18 if rs & 16 != 0 => self.vector(i, how),
            18 => {
                let e = i >> 7 & 15;
                match rs {
                    0 if e & 1 == 0 => { let (v, d) = (self.vget(rd as usize), self.set(rt)); self.put(0x0E00_2C00 | (e * 2 + 2) << 16 | v << 5 | d) }
                    4 if e & 1 == 0 => { let (v, t) = (self.vmod(rd as usize), self.get(rt)); self.put(0x4E00_1C00 | (e * 2 + 2) << 16 | t << 5 | v) }
                    0 | 2 | 4 | 6 => self.call(i, how),
                    _ => {}
                }
            }
            op @ (32 | 33 | 35 | 36 | 37 | 39) => {
                self.address(rs, imm, match op { 32 | 36 => 1, 33 | 37 => 2, _ => 4 }, slot);
                let d = self.set(rt);
                self.op(match op { 32 => 0x38E0_6800, 36 => 0x3860_6800, 33 | 37 => 0x7860_6800, _ => 0xB860_6800 }, d, MEM, 9);
                match op { 33 => { self.put(0x5AC0_0400 | d << 5 | d); self.put(0x1300_3C00 | d << 5 | d) } 37 => self.put(0x5AC0_0400 | d << 5 | d), 35 | 39 => self.put(0x5AC0_0800 | d << 5 | d), _ => {} }
            }
            op @ (40 | 41 | 43) => {
                self.address(rs, imm, match op { 40 => 1, 41 => 2, _ => 4 }, slot);
                let t = self.get(rt);
                match op {
                    40 => self.op(0x3820_6800, t, MEM, 9),
                    41 => { self.put(0x5AC0_0400 | t << 5 | 10); self.op(0x7820_6800, 10, MEM, 9) }
                    _ => { self.put(0x5AC0_0800 | t << 5 | 10); self.op(0xB820_6800, 10, MEM, 9) }
                }
            }
            50 | 58 => self.exchange(i, how, slot),
            _ => {}
        }
        self.done += 1;
        true
    }

    /// Un registre vectoriel lu ou écrit en mémoire ; les formes rares passent par l'interprète.
    fn exchange(&mut self, i: u32, how: u8, slot: Option<Next>) {
        let (rs, vt, op, e) = (i >> 21 & 31, (i >> 16 & 31) as usize, i >> 11 & 31, i >> 7 & 15);
        let imm = (i as i32) << 25 >> 25;
        let load = i >> 26 == 50;
        let (shift, size, good) = match op { 1 => (1, 2, e & 1 == 0), 2 => (2, 4, e & 3 == 0), 3 => (3, 8, e & 7 == 0), 4 => (4, 16, e == 0), 6 | 7 => (3, 8, e == 0), _ => (0, 0, false) };
        if !good { return self.call(i, how) }
        self.address(rs, imm << shift, size, slot);
        // Mal rangée, elle tourne en rond dans son bloc de seize octets.
        if op == 4 { self.put(0x7200_0C1F | 9 << 5); self.bail(NE, slot) }
        if load && op > 4 { self.put(0x7200_081F | 9 << 5); self.bail(NE, slot) }
        if load {
            match op {
                1 => { self.op(0x7860_6800, 10, MEM, 9); self.put(0x5AC0_0400 | 10 << 5 | 10); let v = self.vmod(vt); self.put(0x4E00_1C00 | (e * 2 + 2) << 16 | 10 << 5 | v) }
                2 | 3 => {
                    self.op(if op == 2 { 0xBC60_6800 } else { 0xFC60_6800 }, 0, MEM, 9);
                    self.put(REV16);
                    let v = self.vmod(vt);
                    self.put(0x6E00_0400 | if op == 2 { e * 2 + 4 } else { e * 2 + 8 } << 16 | v);
                }
                4 => { let v = self.vset(vt); self.op(0x3CE0_6800, v, MEM, 9); self.put(REV16 | v << 5 | v) }
                _ => {
                    self.op(0xFC60_6800, 0, MEM, 9);
                    let v = self.vset(vt);
                    if op == 7 { self.put(0x2F0F_A400 | v) } else { self.put(0x4F00_E401); self.op(0x4E00_3800, v, 1, 0) }
                }
            }
        } else {
            let v = self.vget(vt);
            match op {
                1 => { self.put(0x0E00_3C00 | (e * 2 + 2) << 16 | v << 5 | 10); self.put(0x5AC0_0400 | 10 << 5 | 10); self.op(0x7820_6800, 10, MEM, 9) }
                2 | 3 => {
                    self.put(REV16 | v << 5);
                    if e > 0 { self.put(0x4E00_0400 | if op == 2 { e * 2 + 4 } else { e * 2 + 8 } << 16) }
                    self.op(if op == 2 { 0xBC20_6800 } else { 0xFC20_6800 }, 0, MEM, 9);
                }
                4 => { self.put(REV16 | v << 5); self.op(0x3CA0_6800, 0, MEM, 9) }
                _ => { self.put(if op == 6 { 0x0F08_8400 } else { 0x0F09_8400 } | v << 5); self.op(0xFC20_6800, 0, MEM, 9) }
            }
        }
    }

    // --- Calculs sur huit voies ---

    /// Le second terme, avec ses voies répétées. Peut occuper v7.
    fn turn(&mut self, vt: usize, e: u32) -> u32 {
        let v = self.vget(vt);
        match e {
            0 | 1 => return v,
            2 | 3 => self.op(if e == 2 { TRN1 } else { TRN2 }, 7, v, v),
            4..=7 => { self.op(if e & 1 == 0 { TRN1 } else { TRN2 }, 7, v, v); self.op(if e < 6 { 0x4E80_2800 } else { 0x4E80_6800 }, 7, 7, 7) }
            _ => self.put(0x4E00_0400 | ((e - 8) * 4 + 2) << 16 | v << 5 | 7),
        }
        7
    }
    fn copy(&mut self, r: usize, from: u32) { let d = self.vset(r); self.op(ORR, d, from, from) }
    fn zero(&mut self, r: usize) { let d = self.vset(r); self.put(0x4F00_E400 | d) }
    fn both(&mut self, op: u32, d: u32, s: u32, t: u32) { self.op(op, d, s, t); self.op(op | UPPER, d + 1, s, t) }
    /// Ramène huit valeurs de 32 bits, dans v`a` et la suivante, à seize bits, dans v0.
    fn narrow(&mut self, a: u32) { self.op(SQXTN, 0, a, 0); self.op(SQXTN | UPPER, 0, a + 1, 0) }
    /// Le milieu du total, ramené dans ses bornes, dans v0.
    fn high(&mut self) {
        let (h, m) = (self.vget(AH), self.vget(AM));
        (self.op(ZIP1, 0, m, h), self.op(ZIP2, 1, m, h));
        self.narrow(0);
    }
    /// Sa partie basse, de même.
    fn low(&mut self) {
        let (h, m, l) = (self.vget(AH), self.vget(AM), self.vget(AL));
        self.op(SIGN, 0, m, 0);
        self.op(CMEQ, 0, 0, h);
        self.op(SIGN, 1, h, 0);
        self.op(NOT, 1, 1, 0);
        self.op(BSL, 0, l, 1);
    }
    /// Produit d'un terme signé et d'un terme qui ne l'est pas : bas, haut et signe dans v1, v2, v3.
    fn mixed(&mut self, signed: u32, plain: u32) {
        self.both(SMULL, 4, signed, plain);
        (self.op(UZP1, 1, 4, 5), self.op(UZP2, 2, 4, 5));
        self.op(SIGN, 5, plain, 0);
        self.op(AND, 5, 5, signed);
        self.op(ADD, 2, 2, 5);
        self.op(SIGN, 3, 2, 0);
    }
    /// Ajoute au total le produit rangé dans v1, v2, v3 ; ou v1 seul, s'il est petit.
    fn gather(&mut self, small: bool) {
        let (h, m, l) = (self.vmod(AH), self.vmod(AM), self.vmod(AL));
        self.op(ADD, l, l, 1);
        self.op(CMHI, 4, 1, l);
        if !small { self.op(ADD, m, m, 2); self.op(CMHI, 5, 2, m) }
        self.op(SUB, m, m, 4);
        self.op(ZERO, 6, m, 0);
        self.op(AND, 6, 6, 4);
        if !small { self.op(ORR, 6, 6, 5); self.op(ADD, h, h, 3) }
        self.op(SUB, h, h, 6);
    }

    fn vector(&mut self, i: u32, how: u8) {
        let e = i >> 21 & 15;
        let (vt, vs, vd, op) = ((i >> 16 & 31) as usize, (i >> 11 & 31) as usize, (i >> 6 & 31) as usize, i & 63);
        match op { 55 | 63 => return, 0 | 4..=8 | 12..=17 | 20 | 21 | 29 | 32..=35 | 39..=45 | 51 => {} _ => return self.call(i, how) }
        if op == 29 { return if (8..11).contains(&e) { let a = self.vget(AH + e as usize - 8); self.copy(vd, a) } else { self.zero(vd) } }
        let (s, t) = (self.vget(vs), self.turn(vt, e));
        match op {
            0 => {
                self.both(SMULL, 4, s, t);
                (self.put(0x4F31_2400 | 4 << 5 | 2), self.put(0x4F31_2400 | 5 << 5 | 3)); // srshr #15
                self.op(UZP1, 4, 4, 5);
                self.put(0x4F11_5400 | 4 << 5 | 4);
                self.put(0x4F04_A405); // 0x8000 partout
                let l = self.vset(AL);
                self.op(EOR, l, 4, 5);
                let (m, h) = (self.vset(AM), self.vset(AH));
                (self.op(UZP1, m, 2, 3), self.op(UZP2, h, 2, 3));
                self.narrow(2);
            }
            4 | 12 => {
                self.both(UMULL, 4, s, t);
                self.op(UZP2, 1, 4, 5);
                if op == 4 { (self.zero(AH), self.zero(AM)); self.copy(AL, 1); self.op(ORR, 0, 1, 1) } else { self.gather(true); self.low() }
            }
            5 | 6 | 13 | 14 => {
                if op & 1 != 0 { self.mixed(s, t) } else { self.mixed(t, s) }
                if op < 8 {
                    (self.copy(AL, 1), self.copy(AM, 2), self.copy(AH, 3));
                    let r = if op == 5 { 2 } else { 1 };
                    self.op(ORR, 0, r, r);
                } else { self.gather(false); if op == 13 { self.high() } else { self.low() } }
            }
            7 | 15 => {
                if op == 7 { self.both(SMULL, 2, s, t); self.zero(AL) } else {
                    let (h, m) = (self.vget(AH), self.vget(AM));
                    (self.op(ZIP1, 2, m, h), self.op(ZIP2, 3, m, h));
                    self.both(SMLAL, 2, s, t);
                }
                let (m, h) = (self.vset(AM), self.vset(AH));
                (self.op(UZP1, m, 2, 3), self.op(UZP2, h, 2, 3));
                self.narrow(2);
            }
            8 => {
                self.both(SMULL, 4, s, t);
                self.op(UZP2, 3, 4, 5);
                self.op(SIGN, 3, 3, 0);
                (self.put(0x4F21_5400 | 4 << 5 | 4), self.put(0x4F21_5400 | 5 << 5 | 5));
                (self.op(UZP1, 1, 4, 5), self.op(UZP2, 2, 4, 5));
                self.gather(false);
                self.high();
            }
            16 | 17 => {
                let c = self.vget(CO_L);
                self.both(if op == 16 { SADDL } else { SSUBL }, 2, s, t);
                let w = if op == 16 { SSUBW } else { SADDW };
                (self.op(w, 2, 2, c), self.op(w | UPPER, 3, 3, c));
                let l = self.vset(AL);
                self.op(UZP1, l, 2, 3);
                self.narrow(2);
                (self.zero(CO_H), self.zero(CO_L));
            }
            20 => { self.op(ADD, 0, s, t); let c = self.vset(CO_L); self.op(CMHI, c, s, 0); self.zero(CO_H); self.copy(AL, 0) }
            21 => {
                self.op(SUB, 0, s, t);
                let (c, h) = (self.vset(CO_L), self.vset(CO_H));
                self.op(CMHI, c, t, s);
                (self.op(CMEQ, h, s, t), self.op(NOT, h, h, 0));
                self.copy(AL, 0);
            }
            32..=35 => {
                let (h, l) = (self.vget(CO_H), self.vget(CO_L));
                self.op(CMEQ, 0, s, t);
                match op {
                    32 => { (self.op(AND, 0, 0, h), self.op(AND, 0, 0, l)); self.op(CMGT, 1, t, s); self.op(ORR, 0, 0, 1) }
                    33 => self.op(BIC, 0, 0, h),
                    34 => { self.op(NOT, 0, 0, 0); self.op(ORR, 0, 0, h) }
                    _ => { self.op(AND, 1, h, l); self.op(BIC, 0, 0, 1); self.op(CMGT, 1, s, t); self.op(ORR, 0, 0, 1) }
                }
                self.copy(CC_L, 0);
                self.op(BSL, 0, s, t);
                (self.copy(AL, 0), self.zero(CC_H), self.zero(CO_H), self.zero(CO_L));
            }
            39 => {
                let c = self.vget(CC_L);
                self.op(ORR, 0, c, c);
                self.op(BSL, 0, s, t);
                (self.copy(AL, 0), self.zero(CO_H), self.zero(CO_L));
            }
            40..=45 => {
                self.op([AND, ORR, EOR][(op as usize - 40) / 2], 0, s, t);
                if op & 1 != 0 { self.op(NOT, 0, 0, 0) }
                self.copy(AL, 0);
            }
            _ => {
                self.copy(AL, t);
                let d = self.vmod(vd);
                let k = vs as u32 & 7;
                self.put(0x6E00_0400 | (k * 4 + 2) << 16 | (k * 2) << 11 | t << 5 | d);
                return;
            }
        }
        self.copy(vd, 0);
    }
}
