//! Traduit le programme du jeu en instructions de l'appareil (ARM 64 bits), bloc par bloc.
//!
//! Seul le courant est traduit : les appels au système et les calculs vectoriels rares restent à
//! l'interprète de `cpu.rs` et `vfpu.rs`. Les instructions sont comptées comme lui : les deux
//! donnent le même jeu.

use crate::cpu::Regs;
use crate::mem::{Mem, RAM as MAIN, SPAD, VRAM};
use crate::vfpu::{CASES, cell, cells};
use emu_core::zone::{Quick, Zone};
use std::collections::HashMap;
use std::mem::offset_of;

const SIZE: usize = 24 << 20;
const JUMPS: usize = 16384;
/// Instructions du jeu par bloc, au plus.
const LONG: usize = 64;

/// Ce que le code traduit reçoit et rend.
#[repr(C)]
pub struct Ctx { cpu: *mut Regs, ram: *mut u8, left: i64, stamp: u64, jumps: *const [u64; 2], mem: *const Mem }

/// Pourquoi le code traduit s'arrête.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// Au début d'un bloc à trouver.
    Seek,
    /// Une instruction pour l'interprète.
    Step,
    /// Il reste moins d'un bloc à faire.
    Late,
}

struct Block { words: Vec<u32>, entry: usize }

pub struct Jit {
    code: Zone,
    used: usize,
    leave: usize,
    far: usize,
    blocks: Vec<Block>,
    known: HashMap<u32, Vec<u32>, Quick>,
    /// Sauts écrits vers un bloc qui n'existait pas encore.
    waiting: HashMap<u32, Vec<usize>, Quick>,
    jumps: Box<[[u64; 2]; JUMPS]>,
    epoch: u32,
}

// Registres de l'appareil au rôle fixe.
const CPU: u32 = 19;
const RAM: u32 = 20;
const LEFT: u32 = 21;
const STAMP: u32 = 22;
const YES: u32 = 23;
const TO: u32 = 24;
const TABLE: u32 = 25;
const ZR: u32 = 31;
/// Ceux qui gardent les registres du jeu le temps d'un bloc ; ceux d'après 25 survivent à un appel.
const POOL: [u32; 17] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 26, 27, 28, 29];

const EQ: u32 = 0;
const NE: u32 = 1;
const LO: u32 = 3;
const MI: u32 = 4;
const VS: u32 = 6;
const VC: u32 = 7;
const LS: u32 = 9;
const GE: u32 = 10;
const LT: u32 = 11;
const GT: u32 = 12;
const LE: u32 = 13;

pub fn covers(pc: u32) -> bool { (pc & 0x1FFF_FFFF).wrapping_sub(0x0800_0000) < MAIN as u32 - 8 && pc & 3 == 0 }

/// Un calcul vectoriel, fait par le même code que l'interprète. Rend 0 si l'instruction n'existe pas.
extern "C" fn vector(c: *mut Ctx, op: u32) -> u64 {
    // SAFETY : `go` tient ces deux objets, que le code traduit n'utilise pas pendant l'appel.
    let (cpu, mem) = unsafe { (&mut *(*c).cpu, &*(*c).mem) };
    cpu.vector(mem, op, 0) as u64
}

impl Jit {
    pub fn new() -> Option<Box<Self>> {
        let mut j = Box::new(Self { code: Zone::new(SIZE)?, used: 0, leave: 0, far: 0, blocks: vec![], known: HashMap::default(), waiting: HashMap::default(), jumps: vec![[!0, 0]; JUMPS].into_boxed_slice().try_into().unwrap(), epoch: 1 });
        j.clear();
        Some(j)
    }
    /// Oublie tout, et remet l'entrée, la sortie et le chemin des adresses rares au début de la zone.
    fn clear(&mut self) {
        (self.blocks.clear(), self.known.clear(), self.waiting.clear());
        self.jumps.fill([!0, 0]);
        let pairs = [(19, 20), (21, 22), (23, 24), (25, 26), (27, 28), (29, 30)];
        let mut a = vec![0xD101_C3FF]; // sub sp, sp, #112
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA900_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.push(0xF900_33E0); // str x0, [sp, #96]
        let x = |off: usize, to: u32| 0xF940_0000 | (off as u32 / 8) << 10 | to;
        a.extend([x(offset_of!(Ctx, cpu), CPU), x(offset_of!(Ctx, ram), RAM), x(offset_of!(Ctx, left), LEFT), x(offset_of!(Ctx, stamp), STAMP), x(offset_of!(Ctx, jumps), TABLE), 0xD61F_0020]);
        self.leave = a.len();
        // Sortie : la raison est dans w9.
        a.extend([0xF940_33E0, 0xF900_0000 | (offset_of!(Ctx, left) as u32 / 8) << 10 | LEFT, 0x2A09_03E0]);
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA940_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.extend([0x9101_C3FF, 0xD65F_03C0]);
        self.far = a.len();
        // La place d'une adresse w11 hors de la mémoire principale, dans x10 ; comme `mem::place`.
        let rest = (MAIN + VRAM + SPAD) as u32;
        a.extend([
            0x1200_7000 | 11 << 5 | 9, // and w9, w11, #0x1fffffff
            0x5206_0000 | 9 << 5 | 10, // eor w10, w9, #0x04000000
            0x5317_7C00 | 10 << 5 | 17, // lsr w17, w10, #23
            0x3500_0000 | 4 << 5 | 17, // cbnz w17, +4
            0x1200_5000 | 10 << 5 | 10, // and w10, w10, #0x1fffff
            0x3207_0000 | 10 << 5 | 10, // orr w10, w10, #0x02000000
            0xD65F_03C0,
            0x5140_4000 | 9 << 5 | 10, // sub w10, w9, #0x10000
            0x530E_7C00 | 10 << 5 | 17, // lsr w17, w10, #14
            0x3500_0000 | 4 << 5 | 17, // cbnz w17, +4
            0x3207_0000 | 10 << 5 | 10,
            0x1148_0000 | 10 << 5 | 10, // add w10, w10, #0x200000
            0xD65F_03C0,
            0x1200_0C00 | 9 << 5 | 10, // and w10, w9, #15
            0x52A0_0000 | rest >> 16 << 5 | 17,
            0x7280_0000 | (rest & 0xFFFF) << 5 | 17,
            0x0B00_0000 | 17 << 16 | 10 << 5 | 10,
            0xD65F_03C0,
        ]);
        self.code.write(0, &a);
        self.used = a.len();
    }
    /// Le programme a peut-être changé en mémoire.
    pub fn doubt(&mut self) { self.epoch = self.epoch.wrapping_add(1) }

    /// Trouve ou traduit le bloc qui commence à cette adresse.
    fn find(&mut self, m: &Mem, pc: u32) -> usize {
        // Un bloc et ses sorties tiennent toujours dans cette marge.
        if (self.used + 0x10000) * 4 > SIZE { self.clear() }
        if let Some(list) = self.known.get_mut(&pc) {
            let same = |b: &Block| b.words.iter().enumerate().all(|(i, w)| m.r32(pc + i as u32 * 4) == *w);
            if let Some(k) = list.iter().position(|n| same(&self.blocks[*n as usize])) {
                let n = list.remove(k);
                list.insert(0, n);
                let entry = self.blocks[n as usize].entry;
                // SAFETY : le mot juste avant l'entrée date le bloc.
                unsafe { self.code.code.add(entry - 1).write_volatile(self.epoch) }
                return entry;
            }
            if list.len() > 8 { list.truncate(4) }
        }
        let entry = self.used + 1;
        let mut t = Trans { a: vec![self.epoch], base: self.used, leave: self.leave, far: self.far, host: [None; 32], dirty: 0, age: [0; 17], tick: 0, held: 0, later: vec![], cost: 0, pc, pre: [None; 3] };
        let mut links = vec![];
        let words = t.block(m, &mut links);
        let code = std::mem::take(&mut t.a);
        self.code.write(entry - 1, &code);
        self.used += code.len();
        for (at, to) in links {
            match self.known.get(&to).map(|l| self.blocks[l[0] as usize].entry) { Some(e) => self.code.link(at, e), None => self.waiting.entry(to).or_default().push(at) }
        }
        let n = self.blocks.len() as u32;
        self.blocks.push(Block { words, entry });
        self.known.entry(pc).or_default().insert(0, n);
        for at in self.waiting.remove(&pc).unwrap_or_default() { self.code.link(at, entry) }
        entry
    }
    /// Joue à partir de `cpu.pc`, sans dépasser le nombre d'instructions permis.
    pub fn go(&mut self, cpu: &mut Regs, m: &Mem, left: &mut i64) -> Stop {
        let pc = cpu.pc;
        let at = (pc >> 2) as usize % JUMPS;
        let known = self.jumps[at];
        // SAFETY : une adresse gardée dans la table mène à un bloc, daté par le mot qui le précède.
        let entry = if known[0] == pc as u64 && unsafe { *(known[1] as *const u32).sub(1) } == self.epoch { known[1] } else { let e = self.find(m, pc); unsafe { self.code.code.add(e) as u64 } };
        self.jumps[at] = [pc as u64, entry];
        let mut c = Ctx { cpu, ram: m.start(), left: *left, stamp: self.epoch as u64, jumps: self.jumps.as_ptr(), mem: m };
        // SAFETY : code écrit par nous ; il ne touche qu'à `Regs`, à la mémoire (toute adresse y est repliée) et à la table des sauts.
        let why = unsafe {
            let f: extern "C" fn(*mut Ctx, *const u32) -> u32 = std::mem::transmute(self.code.code);
            f(&mut c, entry as *const u32)
        };
        *left = c.left;
        match why { 0 => Stop::Seek, 1 => Stop::Step, _ => Stop::Late }
    }
}

/// Une sortie écrite après le bloc.
enum Later {
    /// L'adresse n'est pas en mémoire principale : sa place se cherche, puis on revient.
    Far { at: usize, back: usize },
    /// L'instruction en cours est finalement pour l'interprète ; tout est déjà rangé.
    Step { at: usize, pc: u32, spent: u32, slot: Option<Next> },
}
/// Où l'on ira après l'instruction qui suit un saut.
#[derive(Clone, Copy)]
enum Next { Fixed(u32), Either(u32, u32), Register }

struct Trans {
    a: Vec<u32>, base: usize, leave: usize, far: usize,
    /// Registre de l'appareil (rang dans `POOL`) qui garde chaque registre du jeu.
    host: [Option<u8>; 32], dirty: u32, age: [u32; 17], tick: u32, held: u32,
    later: Vec<Later>, cost: u32, pc: u32,
    /// Préfixes vectoriels en vigueur, quand on les connaît.
    pre: [Option<u32>; 3],
}

const NONE: [Option<u32>; 3] = [Some(0xE4), Some(0xE4), Some(0)];
const fn reg(r: u32) -> u32 { offset_of!(Regs, r) as u32 / 4 + r }
const LDR: u32 = 0xB940_0000;
const STR: u32 = 0xB900_0000;
const FLDR: u32 = 0xBD40_0000;
const FSTR: u32 = 0xBD00_0000;
const FADD: u32 = 0x1E20_2800;
const FSUB: u32 = 0x1E20_3800;
const FMUL: u32 = 0x1E20_0800;
const FDIV: u32 = 0x1E20_1800;

impl Trans {
    fn put(&mut self, w: u32) { self.a.push(w) }
    fn rrr(&mut self, op: u32, d: u32, n: u32, m: u32) { self.put(op | m << 16 | n << 5 | d) }
    fn at(&self) -> usize { self.base + self.a.len() }

    // --- Registres ---

    fn room(&mut self) -> usize {
        self.tick += 1;
        let free = (0..POOL.len()).find(|k| !self.host.contains(&Some(*k as u8)) && self.held >> k & 1 == 0);
        let k = free.unwrap_or_else(|| (0..POOL.len()).filter(|k| self.held >> k & 1 == 0).min_by_key(|k| self.age[*k]).unwrap());
        if let Some(r) = self.host.iter().position(|h| *h == Some(k as u8)) {
            if self.dirty >> r & 1 != 0 { self.put(STR | reg(r as u32) << 10 | CPU << 5 | POOL[k]); self.dirty &= !(1 << r) }
            self.host[r] = None;
        }
        (self.age[k], self.held) = (self.tick, self.held | 1 << k);
        k
    }
    /// Un registre du jeu, prêt à être lu.
    fn get(&mut self, r: u32) -> u32 {
        if r == 0 { return ZR }
        if let Some(k) = self.host[r as usize] { self.tick += 1; self.age[k as usize] = self.tick; self.held |= 1 << k; return POOL[k as usize] }
        let k = self.room();
        self.put(LDR | reg(r) << 10 | CPU << 5 | POOL[k]);
        self.host[r as usize] = Some(k as u8);
        POOL[k]
    }
    /// Un registre du jeu, sur le point d'être écrit.
    fn set(&mut self, r: u32) -> u32 {
        if r == 0 { return 16 }
        if let Some(k) = self.host[r as usize] { self.dirty |= 1 << r; self.tick += 1; self.age[k as usize] = self.tick; self.held |= 1 << k; return POOL[k as usize] }
        let k = self.room();
        self.dirty |= 1 << r;
        self.host[r as usize] = Some(k as u8);
        POOL[k]
    }
    fn save(&mut self) {
        for r in 1..32 { if self.dirty >> r & 1 != 0 { let x = POOL[self.host[r as usize].unwrap() as usize]; self.put(STR | reg(r) << 10 | CPU << 5 | x) } }
        self.dirty = 0;
    }

    // --- Petits outils ---

    fn constant(&mut self, d: u32, v: u32) {
        if v >> 16 == 0 { return self.put(0x5280_0000 | v << 5 | d) }
        if !v >> 16 == 0 { return self.put(0x1280_0000 | !v << 5 | d) }
        self.put(0x52A0_0000 | v >> 16 << 5 | d);
        if v & 0xFFFF != 0 { self.put(0x7280_0000 | (v & 0xFFFF) << 5 | d) }
    }
    fn cset(&mut self, d: u32, c: u32) { self.put(0x1A9F_07E0 | (c ^ 1) << 12 | d) }
    fn csel(&mut self, d: u32, yes: u32, no: u32, c: u32) { self.put(0x1A80_0000 | no << 16 | c << 12 | yes << 5 | d) }
    fn mov(&mut self, d: u32, n: u32) { self.rrr(0x2A00_0000, d, ZR, n) }
    fn add_imm(&mut self, d: u32, n: u32, imm: i32) {
        if n == ZR { return self.constant(d, imm as u32) }
        match imm {
            0..=4095 => self.put(0x1100_0000 | (imm as u32) << 10 | n << 5 | d),
            -4095..0 => self.put(0x5100_0000 | (-imm as u32) << 10 | n << 5 | d),
            _ => { self.constant(9, imm as u32); self.rrr(0x0B00_0000, d, n, 9) }
        }
    }
    /// Lit ou écrit un champ de `Regs`.
    fn field(&mut self, op: u32, off: usize, x: u32) { self.put(op | (off as u32 / 4) << 10 | CPU << 5 | x) }
    fn float(&mut self, op: u32, x: u32, r: u32) { self.field(op, offset_of!(Regs, f) + r as usize * 4, x) }
    fn part(&mut self, op: u32, x: u32, c: usize) { self.field(op, offset_of!(Regs, v) + c * 4, x) }
    fn control(&mut self, op: u32, x: u32, k: usize) { self.field(op, offset_of!(Regs, vc) + k * 4, x) }
    fn spend(&mut self, n: u32) { if n > 0 { self.put(0xD100_0000 | n << 10 | LEFT << 5 | LEFT) } }
    fn leave(&mut self, why: u32) {
        self.put(0x5280_0000 | why << 5 | 9);
        let by = self.leave as i64 - self.at() as i64;
        self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
    }
    fn set_pc(&mut self, pc: u32) {
        self.constant(10, pc);
        self.field(STR, offset_of!(Regs, pc), 10);
        self.put(0x1100_1000 | 10 << 5 | 10);
        self.field(STR, offset_of!(Regs, npc), 10);
    }
    /// Passe la main à un autre bloc.
    fn onward(&mut self, to: u32, links: &mut Vec<(usize, u32)>) {
        if covers(to) {
            links.push((self.at(), to));
            // En attendant, une sortie ordinaire, juste après.
            self.put(0x1400_0001);
        }
        self.set_pc(to);
        self.leave(0);
    }
    /// Va à l'adresse contenue dans `TO`, par la table des derniers sauts.
    fn dynamic(&mut self) {
        self.put(0xD342_3C00 | TO << 5 | 9); // ubfx x9, x24, #2, #14
        self.put(0x8B09_1000 | TABLE << 5 | 10); // add x10, x25, x9, lsl #4
        self.put(0xA940_4140 | 11); // ldp x11, x16, [x10]
        self.rrr(0xEB00_0000, ZR, 11, TO);
        self.put(0x5400_0041); // b.ne +2
        self.put(0xD61F_0200); // br x16
        self.field(STR, offset_of!(Regs, pc), TO);
        self.put(0x1100_1000 | TO << 5 | 10);
        self.field(STR, offset_of!(Regs, npc), 10);
        self.leave(0);
    }

    // --- Bloc ---

    fn block(&mut self, m: &Mem, links: &mut Vec<(usize, u32)>) -> Vec<u32> {
        let start = self.pc;
        // Le bloc est-il à jour ? A-t-on le droit de le finir ?
        self.put(0x18FF_FFE0 | 9); // ldr w9, [pc, #-4]
        self.rrr(0x6B00_0000, ZR, 9, STAMP);
        let old = self.a.len();
        self.put(0x5400_0000 | NE);
        let time = self.a.len();
        self.put(0);
        let late = self.a.len();
        self.put(0x5400_0000 | LT);
        let mut words = vec![];
        let mut most = 0;
        loop {
            // Le bloc s'arrête là : au suivant.
            if words.len() >= LONG || !covers(self.pc) {
                self.save();
                self.spend(self.cost);
                most = most.max(self.cost);
                self.onward(self.pc, links);
                break;
            }
            let i = m.r32(self.pc);
            words.push(i);
            self.held = 0;
            if let Some((to, likely)) = self.fork(i) {
                let at = self.pc;
                let d = m.r32(at.wrapping_add(4));
                words.push(d);
                self.cost += 1;
                let spent = self.cost;
                most = spent + 1;
                self.save();
                let mut skip = None;
                if likely {
                    // Sans le saut, l'instruction suivante ne se fait pas.
                    skip = Some(self.a.len());
                    self.put(0x3400_0000 | YES);
                }
                self.pc = at.wrapping_add(4);
                let to = if likely && let Next::Either(t, _) = to { Next::Fixed(t) } else { to };
                self.held = 0;
                if self.plain(d, Some(to)) {
                    self.cost += 1;
                    self.save();
                    self.spend(self.cost);
                    match to {
                        Next::Fixed(t) => self.onward(t, links),
                        Next::Register => self.dynamic(),
                        Next::Either(t, f) => {
                            let k = self.a.len();
                            self.put(0x3400_0000 | YES);
                            self.onward(t, links);
                            self.a[k] |= ((self.a.len() - k) as u32) << 5;
                            self.onward(f, links);
                        }
                    }
                } else {
                    // L'instruction suivante est pour l'interprète.
                    self.save();
                    self.spend(spent);
                    self.pending(to);
                    self.leave(1);
                }
                if let Some(k) = skip {
                    self.a[k] |= ((self.a.len() - k) as u32) << 5;
                    self.spend(spent);
                    self.onward(at.wrapping_add(8), links);
                }
                break;
            }
            if !self.plain(i, None) {
                self.save();
                self.spend(self.cost);
                most = most.max(self.cost);
                self.set_pc(self.pc);
                self.leave(1);
                break;
            }
            self.cost += 1;
            self.pc = self.pc.wrapping_add(4);
        }
        self.a[time] = 0xF100_001F | most << 10 | LEFT << 5; // cmp x21, #most
        for (k, why) in [(old, 0), (late, 2)] {
            self.a[k] |= ((self.a.len() - k) as u32) << 5;
            self.set_pc(start);
            self.leave(why);
        }
        for l in std::mem::take(&mut self.later) {
            match l {
                Later::Far { at, back } => {
                    self.a[at] |= ((self.a.len() - at) as u32) << 5;
                    let by = self.far as i64 - self.at() as i64;
                    self.put(0x9400_0000 | by as u32 & 0x3FF_FFFF);
                    let by = back as i64 - self.at() as i64;
                    self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
                }
                Later::Step { at, pc, spent, slot } => {
                    self.a[at] |= ((self.a.len() - at) as u32) << 5;
                    self.spend(spent);
                    self.pc = pc;
                    match slot { Some(n) => self.pending(n), None => self.set_pc(pc) }
                    self.leave(1);
                }
            }
        }
        words
    }
    /// Note l'état entre un saut et l'instruction qui le suit, à `self.pc`.
    fn pending(&mut self, n: Next) {
        self.set_pc(self.pc);
        match n {
            Next::Fixed(t) => self.constant(TO, t),
            Next::Register => {}
            Next::Either(t, f) => {
                (self.constant(TO, t), self.constant(10, f));
                self.put(0x7100_001F | YES << 5);
                self.csel(TO, TO, 10, NE);
            }
        }
        self.field(STR, offset_of!(Regs, npc), TO);
    }

    /// Un saut : prépare la condition dans `YES` ou l'adresse dans `TO` ; dit où l'on va, et si
    /// l'instruction qui suit dépend du saut.
    fn fork(&mut self, i: u32) -> Option<(Next, bool)> {
        let (rs, rt) = (i >> 21 & 31, i >> 16 & 31);
        let near = self.pc.wrapping_add(4).wrapping_add((i as i16 as i32 as u32) << 2);
        let far = self.pc & 0xF000_0000 | (i & 0x3FF_FFFF) << 2;
        let back = self.pc.wrapping_add(8);
        let op = i >> 26;
        let mut likely = matches!(op, 0x14..=0x17);
        let zero = |t: &mut Self, c: u32| { let s = t.get(rs); if s == ZR { t.put(0x6B1F_03FF) } else { t.put(0x7100_001F | s << 5) } t.cset(YES, c) };
        match op {
            0 if matches!(i & 63, 8 | 9) => {
                let s = self.get(rs);
                self.mov(TO, s);
                if i & 63 == 9 { let d = self.set(i >> 11 & 31); self.constant(d, back) }
                return Some((Next::Register, false));
            }
            1 => {
                zero(self, if rt & 1 != 0 { GE } else { LT });
                if rt & 16 != 0 { let d = self.set(31); self.constant(d, back) }
                likely = rt & 2 != 0;
            }
            2 => return Some((Next::Fixed(far), false)),
            3 => { let d = self.set(31); self.constant(d, back); return Some((Next::Fixed(far), false)) }
            4 | 5 | 0x14 | 0x15 => {
                let (s, t) = (self.get(rs), self.get(rt));
                self.rrr(0x6B00_0000, ZR, s, t);
                self.cset(YES, if op & 1 == 0 { EQ } else { NE });
            }
            6 | 0x16 => zero(self, LE),
            7 | 0x17 => zero(self, GT),
            0x11 | 0x12 if rs == 8 => {
                let bit = if op == 0x11 { self.field(LDR, offset_of!(Regs, fcr), YES); 23 } else { self.control(LDR, YES, 3); i >> 18 & 7 };
                self.put(0x5300_0000 | bit << 16 | bit << 10 | YES << 5 | YES); // ubfx w23, w23, #bit, #1
                if rt & 1 == 0 { self.put(0x5200_0000 | YES << 5 | YES) }
                likely = rt & 2 != 0;
            }
            _ => return None,
        }
        Some((Next::Either(near, back), likely))
    }

    /// Met dans x10 la place en mémoire d'une adresse ; dans w11, l'adresse.
    fn address(&mut self, rs: u32, imm: i32, whole: bool) {
        let s = self.get(rs);
        self.add_imm(11, s, imm);
        self.put(if whole { 0x121E_6800 } else { 0x1200_7000 } | 11 << 5 | 10); // and w10, w11, #0x1ffffffc ou #0x1fffffff
        self.put(0x5205_0000 | 10 << 5 | 10); // eor w10, w10, #0x08000000
        self.put(0x5319_7C00 | 10 << 5 | 9); // lsr w9, w10, #25
        let at = self.a.len();
        self.put(0x3500_0000 | 9); // cbnz w9
        if whole {
            // La place d'une adresse hors mémoire principale se calcule sur le mot entier.
            self.later.push(Later::Far { at, back: self.at() });
            self.put(0x121E_7400 | 10 << 5 | 10); // and w10, w10, #0xfffffffc
        } else {
            self.later.push(Later::Far { at, back: self.at() });
        }
    }
    fn wide(&mut self) {
        self.field(STR, offset_of!(Regs, lo), 9);
        self.put(0xD360_FC00 | 9 << 5 | 9); // lsr x9, x9, #32
        self.field(STR, offset_of!(Regs, hi), 9);
    }

    /// Traduit une instruction sans saut ; faux si elle est pour l'interprète.
    fn plain(&mut self, i: u32, slot: Option<Next>) -> bool {
        let (rs, rt, rd, sa) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let imm = i as i16 as i32;
        let (hi, lo) = (offset_of!(Regs, hi), offset_of!(Regs, lo));
        match i >> 26 {
            0 => match i & 63 {
                k @ (0 | 2 | 3) => {
                    if rd == 0 { return true }
                    let (t, d) = (self.get(rt), self.set(rd));
                    self.put(match k {
                        0 => 0x5300_0000 | (32 - sa & 31) << 16 | (31 - sa) << 10,
                        2 if rs & 1 != 0 => 0x1380_0000 | t << 16 | sa << 10,
                        2 => 0x5300_7C00 | sa << 16,
                        _ => 0x1300_7C00 | sa << 16,
                    } | t << 5 | d);
                }
                k @ (4 | 6 | 7) => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(match k { 4 => 0x1AC0_2000, 6 if sa & 1 != 0 => 0x1AC0_2C00, 6 => 0x1AC0_2400, _ => 0x1AC0_2800 }, d, t, s) }
                k @ (0x0A | 0x0B) => {
                    if rd == 0 { return true }
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.get(rd);
                    let d = self.set(rd);
                    if t == ZR { self.put(0x6B1F_03FF) } else { self.put(0x7100_001F | t << 5) }
                    self.csel(d, s, d, if k == 0x0A { EQ } else { NE });
                }
                0x0D | 0x0F => {}
                k @ (0x10 | 0x12) => { let d = self.set(rd); self.field(LDR, if k == 0x10 { hi } else { lo }, d) }
                k @ (0x11 | 0x13) => { let s = self.get(rs); self.field(STR, if k == 0x11 { hi } else { lo }, s) }
                0x16 => { let (s, d) = (self.get(rs), self.set(rd)); self.put(0x5AC0_1000 | s << 5 | d) }
                0x17 => { let (s, d) = (self.get(rs), self.set(rd)); self.rrr(0x2A20_0000, 9, ZR, s); self.put(0x5AC0_1000 | 9 << 5 | d) }
                k @ (0x18 | 0x19) => { let (s, t) = (self.get(rs), self.get(rt)); self.rrr(if k == 0x18 { 0x9B20_7C00 } else { 0x9BA0_7C00 }, 9, s, t); self.wide() }
                k @ (0x1C | 0x1D | 0x2E | 0x2F) => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    (self.field(LDR, lo, 9), self.field(LDR, hi, 10));
                    self.put(0xAA00_8000 | 10 << 16 | 9 << 5 | 9); // orr x9, x9, x10, lsl #32
                    self.put(match k { 0x1C => 0x9B20_0000, 0x1D => 0x9BA0_0000, 0x2E => 0x9B20_8000, _ => 0x9BA0_8000 } | t << 16 | 9 << 10 | s << 5 | 9);
                    self.wide();
                }
                k @ (0x1A | 0x1B) => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if k == 0x1A { 0x1AC0_0C00 } else { 0x1AC0_0800 }, 9, s, t);
                    self.put(0x1B00_8000 | t << 16 | s << 10 | 9 << 5 | 10); // msub w10, w9, wt, ws
                    // Diviser par zéro donne 1 ou -1.
                    self.put(0x1280_0000 | 11);
                    if k == 0x1A {
                        self.rrr(0x6B00_0000, ZR, s, ZR);
                        self.put(0x5A80_0400 | 11 << 16 | GE << 12 | 11 << 5 | 11); // csneg w11, w11, w11, ge
                    }
                    self.rrr(0x6B00_0000, ZR, t, ZR);
                    self.csel(9, 11, 9, EQ);
                    (self.field(STR, lo, 9), self.field(STR, hi, 10));
                }
                k @ 0x20..=0x27 => {
                    let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd));
                    self.rrr(match k { 0x20 | 0x21 => 0x0B00_0000, 0x22 | 0x23 => 0x4B00_0000, 0x24 => 0x0A00_0000, 0x26 => 0x4A00_0000, _ => 0x2A00_0000 }, d, s, t);
                    if k == 0x27 { self.rrr(0x2A20_0000, d, ZR, d) }
                }
                k @ (0x2A | 0x2B) => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(0x6B00_0000, ZR, s, t); self.cset(d, if k == 0x2A { LT } else { LO }) }
                k @ (0x2C | 0x2D) => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(0x6B00_0000, ZR, s, t); self.csel(d, s, t, if k == 0x2C { GE } else { LE }) }
                _ => return false,
            },
            8 | 9 => { let (s, d) = (self.get(rs), self.set(rt)); self.add_imm(d, s, imm) }
            k @ (10 | 11) => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, imm as u32); self.rrr(0x6B00_0000, ZR, s, 9); self.cset(d, if k == 10 { LT } else { LO }) }
            k @ 12..=14 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, i & 0xFFFF); self.rrr([0x0A00_0000, 0x2A00_0000, 0x4A00_0000][k as usize - 12], d, s, 9) }
            15 => { let d = self.set(rt); self.constant(d, i << 16) }
            0x10 | 0x1C | 0x2F | 0x3F => if i >> 26 == 0x3F { self.pre = [None; 3] },
            0x11 => return self.fpu(i),
            0x1F => match i & 63 {
                0 => { let (s, d) = (self.get(rs), self.set(rt)); self.put(0x5300_0000 | sa << 16 | (sa + rd).min(31) << 10 | s << 5 | d) }
                4 => {
                    if rt == 0 { return true }
                    let s = self.get(rs);
                    self.get(rt);
                    let d = self.set(rt);
                    self.put(0x3300_0000 | (32 - sa & 31) << 16 | rd.saturating_sub(sa) << 10 | s << 5 | d);
                }
                0x20 => {
                    let code = match sa { 2 => 0x5AC0_0400, 3 => 0x5AC0_0800, 16 => 0x1300_1C00, 20 => 0x5AC0_0000, 24 => 0x1300_3C00, _ => return false };
                    let (t, d) = (self.get(rt), self.set(rd));
                    self.put(code | t << 5 | d);
                }
                _ => return false,
            },
            k @ (0x20 | 0x21 | 0x23 | 0x24 | 0x25 | 0x30) => {
                self.address(rs, imm, false);
                let d = self.set(rt);
                self.rrr(match k { 0x20 => 0x38E0_6800, 0x21 => 0x78E0_6800, 0x24 => 0x3860_6800, 0x25 => 0x7860_6800, _ => 0xB860_6800 }, d, RAM, 10);
            }
            k @ (0x22 | 0x26) => {
                if rt == 0 { return true }
                self.address(rs, imm, true);
                let t = self.get(rt);
                let d = self.set(rt);
                self.rrr(0xB860_6800, 10, RAM, 10);
                self.put(0x531D_0400 | 11 << 5 | 9); // ubfiz w9, w11, #3, #2
                if k == 0x22 {
                    self.put(0x521D_0400 | 9 << 5 | 17); // eor w17, w9, #24
                    self.rrr(0x1AC0_2000, 10, 10, 17);
                    self.constant(17, 0xFF_FFFF);
                    self.rrr(0x1AC0_2400, 17, 17, 9);
                    self.rrr(0x0A00_0000, 17, t, 17);
                } else {
                    self.rrr(0x1AC0_2400, 10, 10, 9);
                    self.put(0x1280_0000 | 17);
                    self.rrr(0x1AC0_2400, 17, 17, 9);
                    self.rrr(0x0A20_0000, 17, t, 17);
                }
                self.rrr(0x2A00_0000, d, 17, 10);
            }
            k @ (0x28 | 0x29 | 0x2B | 0x38) => {
                self.address(rs, imm, false);
                let t = self.get(rt);
                self.rrr(match k { 0x28 => 0x3820_6800, 0x29 => 0x7820_6800, _ => 0xB820_6800 }, t, RAM, 10);
                if k == 0x38 { let d = self.set(rt); self.constant(d, 1) }
            }
            k @ (0x2A | 0x2E) => {
                self.address(rs, imm, true);
                let t = self.get(rt);
                self.put(0x531D_0400 | 11 << 5 | 9);
                if k == 0x2A { self.put(0x521D_0400 | 9 << 5 | 9) }
                let shift = if k == 0x2A { 0x1AC0_2400 } else { 0x1AC0_2000 };
                self.put(0x1280_0000 | 17);
                self.rrr(shift, 17, 17, 9);
                self.rrr(shift, 9, t, 9);
                self.rrr(0xB860_6800, 11, RAM, 10);
                self.rrr(0x0A20_0000, 11, 11, 17);
                self.rrr(0x2A00_0000, 11, 11, 9);
                self.rrr(0xB820_6800, 11, RAM, 10);
            }
            0x31 => { self.address(rs, imm, false); self.rrr(0xB860_6800, 9, RAM, 10); self.float(STR, 9, rt) }
            0x39 => { self.address(rs, imm, false); self.float(LDR, 9, rt); self.rrr(0xB820_6800, 9, RAM, 10) }
            _ => return self.vectorial(i, slot),
        }
        true
    }

    /// Calculs à virgule.
    fn fpu(&mut self, i: u32) -> bool {
        let (ft, fs, fd) = (i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let fcr = offset_of!(Regs, fcr);
        match i >> 21 & 31 {
            0 => { let d = self.set(ft); self.float(LDR, d, fs) }
            2 => { let d = self.set(ft); if fs == 31 { self.field(LDR, fcr, d) } else { self.constant(d, 0x3351) } }
            4 => { let s = self.get(ft); self.float(STR, s, fs) }
            6 => if fs == 31 { let s = self.get(ft); self.constant(9, 0x181_FFFF); self.rrr(0x0A00_0000, 9, s, 9); self.field(STR, fcr, 9) },
            8 => return false,
            16 => match i & 63 {
                k @ 0..=3 => { (self.float(FLDR, 0, fs), self.float(FLDR, 1, ft)); self.rrr([FADD, FSUB, FMUL, FDIV][k as usize], 0, 0, 1); self.float(FSTR, 0, fd) }
                k @ (4 | 5 | 7) => { self.float(FLDR, 0, fs); self.put(match k { 4 => 0x1E21_C000, 5 => 0x1E20_C000, _ => 0x1E21_4000 }); self.float(FSTR, 0, fd) }
                6 => { self.float(LDR, 9, fs); self.float(STR, 9, fd) }
                k @ (12..=15 | 36) => {
                    self.float(FLDR, 0, fs);
                    // Au plus près, vers zéro, vers le haut, vers le bas.
                    const ROUND: [u32; 4] = [0x1E20_0000, 0x1E38_0000, 0x1E28_0000, 0x1E30_0000];
                    if k < 16 { self.put(ROUND[k as usize - 12] | 9) } else {
                        // Le sens de l'arrondi est choisi par le jeu.
                        self.field(LDR, fcr, 17);
                        self.put(0x1200_0400 | 17 << 5 | 17);
                        self.put(ROUND[0] | 9);
                        for m in 1..4 { self.put(ROUND[m as usize] | 10); self.put(0x7100_001F | m << 10 | 17 << 5); self.csel(9, 10, 9, EQ) }
                    }
                    // Ce qui n'est pas un nombre donne la plus grande valeur.
                    self.rrr(0x1E20_2000, 0, 0, 0);
                    self.put(0x12B0_0000 | 10); // mov w10, #0x7fffffff
                    self.csel(9, 10, 9, VS);
                    self.float(STR, 9, fd);
                }
                k @ 48.. => {
                    (self.float(FLDR, 0, fs), self.float(FLDR, 1, ft));
                    self.rrr(0x1E20_2000, 0, 0, 1);
                    match k & 7 {
                        0 => self.constant(9, 0),
                        1 => self.cset(9, VS),
                        2 => self.cset(9, EQ),
                        3 => { self.cset(9, EQ); self.put(0x1A80_0400 | ZR << 16 | VC << 12 | 9 << 5 | 9) }
                        4 => self.cset(9, MI),
                        5 => self.cset(9, LT),
                        6 => self.cset(9, LS),
                        _ => self.cset(9, LE),
                    }
                    self.field(LDR, fcr, 10);
                    self.put(0x3309_0000 | 9 << 5 | 10); // bfi w10, w9, #23, #1
                    self.field(STR, fcr, 10);
                }
                _ => {}
            },
            20 => { self.float(FLDR, 0, fs); self.put(0x5E21_D800); self.float(FSTR, 0, fd) }
            _ => {}
        }
        true
    }

    // --- Calcul vectoriel ---

    /// Les calculs courants sont écrits sur place ; les autres appellent le code de l'interprète.
    fn vectorial(&mut self, op: u32, slot: Option<Next>) -> bool {
        let (rs, rt) = (op >> 21 & 31, op >> 16 & 31);
        let n = (op >> 7 & 1 | op >> 14 & 2) as usize + 1;
        let (vd, vs, vt) = (op & 127, op >> 8 & 127, op >> 16 & 127);
        let far = (op & 0xFFFC) as i16 as i32;
        let k = op >> 23 & 7;
        match op >> 26 {
            // Lire ou écrire un nombre, ou quatre.
            o @ (0x32 | 0x3A | 0x36 | 0x3E) => {
                self.address(rs, far, false);
                self.rrr(0x8B00_0000, 10, RAM, 10);
                let (c, n) = if o & 4 == 0 { (cells(rt | (op & 3) << 5, 1), 1) } else { (cells(rt | (op & 1) << 5, 4), 4) };
                for (i, c) in c.into_iter().take(n).enumerate() {
                    let there = (i as u32) << 10 | 10 << 5 | 9;
                    if o & 8 == 0 { self.put(LDR | there); self.part(STR, 9, c) } else { self.part(LDR, 9, c); self.put(STR | there) }
                }
                return true;
            }
            0x12 => {
                let k = (op & 255) as usize;
                match rs {
                    3 => { let d = self.set(rt); if k < 128 { self.part(LDR, d, cells(k as u32, 1)[0]) } else { self.control(LDR, d, k & 15) } }
                    7 => { let s = self.get(rt); if k < 128 { self.part(STR, s, cells(k as u32, 1)[0]) } else { self.control(STR, s, k & 15); if k & 15 < 3 { self.pre[k & 15] = None } } }
                    _ => return false,
                }
                return true;
            }
            0x37 if op >> 24 & 3 < 3 => {
                let k = (op >> 24 & 3) as usize;
                self.constant(9, op & 0xF_FFFF);
                self.control(STR, 9, k);
                self.pre[k] = Some(op & 0xF_FFFF);
                return true;
            }
            _ => {}
        }
        if let [Some(ps), Some(pt), Some(pd)] = self.pre && pd & 0xFF == 0 && self.usual(op, n, [vd, vs, vt], k, [ps, pt, pd]) {
            // Un préfixe ne sert qu'à l'instruction qui le suit.
            for (k, v) in [ps, pt, pd].into_iter().enumerate() { if Some(v) != NONE[k] { let v = NONE[k].unwrap(); self.constant(9, v); self.control(STR, 9, k) } }
            self.pre = NONE;
            return true;
        }
        // Le travail est fait par une fonction ordinaire : seuls x19 à x29 lui survivent.
        self.save();
        self.put(0xF940_33E0); // ldr x0, [sp, #96]
        self.constant(1, op);
        let f = vector as extern "C" fn(*mut Ctx, u32) -> u64 as usize as u64;
        for k in 0..4u32 { self.put(if k == 0 { 0xD280_0000 } else { 0xF280_0000 } | k << 21 | ((f >> (k * 16)) as u32 & 0xFFFF) << 5 | 9) }
        self.put(0xD63F_0120); // blr x9
        self.host = std::array::from_fn(|r| self.host[r].filter(|k| POOL[*k as usize] > 25));
        self.later.push(Later::Step { at: self.a.len(), pc: self.pc, spent: self.cost, slot });
        self.put(0xB400_0000); // cbz x0
        // Ces lectures et écritures en travers laissent les préfixes en place.
        if !matches!(op >> 26, 0x35 | 0x3D) { self.pre = NONE }
        true
    }
    /// Une source, préfixe compris, dans les registres `to`, `to + 1`…
    fn source(&mut self, r: u32, n: usize, p: u32, to: u32) {
        let c = cells(r, n);
        for i in 0..n {
            let (k, abs, d) = ((p >> (i * 2) & 3) as usize, p >> (8 + i) & 1 != 0, to + i as u32);
            if p >> (12 + i) & 1 != 0 {
                let v = CASES[k + abs as usize * 4];
                self.constant(9, if p >> (16 + i) & 1 != 0 { -v } else { v }.to_bits());
                self.put(0x1E27_0000 | 9 << 5 | d); // fmov s, w9
                continue;
            }
            if k < n { self.part(FLDR, d, c[k]) } else { self.put(0x1E27_0000 | ZR << 5 | d) }
            if abs { self.put(0x1E20_C000 | d << 5 | d) }
            if p >> (16 + i) & 1 != 0 { self.put(0x1E21_4000 | d << 5 | d) }
        }
    }
    /// Range les résultats `s0`, `s1`… sauf ceux que le préfixe masque.
    fn target(&mut self, r: u32, n: usize, pd: u32) {
        let c = cells(r, n);
        for i in 0..n { if pd >> (8 + i) & 1 == 0 { self.part(FSTR, i as u32, c[i]) } }
    }
    /// `d` += `x` ; le premier terme d'une somme s'ajoute à ce que la bibliothèque prend pour zéro.
    fn sum(&mut self, d: u32, x: u32, first: bool) {
        if !first { return self.rrr(FADD, d, d, x) }
        if [0f32; 0].iter().sum::<f32>().is_sign_negative() { self.put(0x1E20_4000 | x << 5 | d) } else { self.put(0x1E27_0000 | ZR << 5 | 7); self.rrr(FADD, d, 7, x) }
    }
    fn usual(&mut self, op: u32, n: usize, [vd, vs, vt]: [u32; 3], k: u32, [ps, pt, pd]: [u32; 3]) -> bool {
        match (op >> 26, k) {
            (0x18, 0 | 1 | 7) | (0x19, 0) | (0x1B, 2 | 3) => {
                (self.source(vs, n, ps, 0), self.source(vt, n, pt, 16));
                let f = match (op >> 26, k) { (0x18, 0) => FADD, (0x18, 1) => FSUB, (0x18, _) => FDIV, (0x19, _) => FMUL, (_, 2) => 0x1E20_7800, _ => 0x1E20_6800 };
                for i in 0..n as u32 { self.rrr(f, i, i, 16 + i) }
                self.target(vd, n, pd);
            }
            (0x19, 1 | 4) => {
                (self.source(vs, n, ps, 4), self.source(vt, n, pt, 16));
                for i in 0..n as u32 {
                    if k == 4 && i as usize == n - 1 { self.sum(0, 16 + i, i == 0) } else { self.rrr(FMUL, 6, 4 + i, 16 + i); self.sum(0, 6, i == 0) }
                }
                self.target(vd, 1, pd);
            }
            (0x19, 2) => {
                (self.source(vs, n, ps, 0), self.source(vt, 1, pt & 0x1_1103, 16));
                if pt & 3 != 0 && pt >> 12 & 1 == 0 { return false }
                for i in 0..n as u32 { self.rrr(FMUL, i, i, 16) }
                self.target(vd, n, pd);
            }
            (0x34, _) if op >> 21 & 31 == 0 && matches!(op >> 16 & 31, 0..=2 | 6 | 7 | 16) => {
                let one = 1f32.to_bits();
                match op >> 16 & 31 {
                    0 => self.source(vs, n, ps, 0),
                    1 => { self.source(vs, n, ps, 0); for i in 0..n as u32 { self.put(0x1E20_C000 | i << 5 | i) } }
                    2 => { self.source(vs, n, ps, 0); for i in 0..n as u32 { self.put(0x1E21_4000 | i << 5 | i) } }
                    16 => { self.source(vs, n, ps, 16); self.constant(9, one); self.put(0x1E27_0000 | 9 << 5 | 6); for i in 0..n as u32 { self.rrr(FDIV, i, 6, 16 + i) } }
                    v => { self.constant(9, if v == 7 { one } else { 0 }); for i in 0..n as u32 { self.put(0x1E27_0000 | 9 << 5 | i) } }
                }
                self.target(vd, n, pd);
            }
            (0x3C, 1..=3) => {
                // Un point ou une direction par une matrice.
                let side = k as usize + 1;
                let t = cells(vt, n);
                for i in 0..n.min(side) { self.part(FLDR, 16 + i as u32, t[i]) }
                for i in 0..side {
                    let d = i as u32;
                    for c in 0..n.min(side) {
                        self.part(FLDR, 4, cell(vs, side, i, c));
                        self.rrr(FMUL, 4, 4, 16 + c as u32);
                        self.sum(d, 4, c == 0);
                    }
                    if n < side { self.part(FLDR, 4, cell(vs, side, i, side - 1)) } else { self.put(0x1E27_0000 | ZR << 5 | 4) }
                    self.rrr(FADD, d, d, 4);
                }
                self.target(vd, side, pd);
            }
            _ => return false,
        }
        true
    }
}
