//! Traduit le programme du jeu en instructions de l'appareil (ARM 64 bits), bloc par bloc.
//!
//! Comme sur la N64, seul le courant est traduit : les registres des puces, les exceptions et le
//! programme de démarrage restent à l'interprète de `cpu.rs`. Le temps est compté exactement comme
//! lui, cache d'instructions compris : les deux donnent le même jeu, au cycle près.
//!
//! Un jeu qui change son programme doit vider le cache de la console : les blocs sont alors
//! comparés à la mémoire avant de resservir, et par prudence aussi à chaque image.

use crate::cpu::Cpu;
use crate::hw::Hw;
use emu_core::zone::{Quick, Zone};
use std::collections::HashMap;
use std::mem::offset_of;

const SIZE: usize = 16 << 20;
const JUMPS: usize = 4096;
/// Où le processeur va à chaque interruption.
const VECTOR: u32 = 0x8000_0080;
/// Instructions du jeu par bloc, au plus.
const LONG: usize = 32;
/// Temps qu'un bloc peut prendre, à peu près : les puces ont un rendez-vous tous les 768 cycles.
const WORST: u32 = 160;

/// Ce que le code traduit reçoit et rend.
#[repr(C)]
pub struct Ctx { cpu: *mut Cpu, ram: *mut u8, pad: *mut u8, now: u64, end: u64, stamp: u64, jumps: *const [u64; 2], hw: *mut Hw, value: u64 }

/// Pourquoi le code traduit s'arrête.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// Au début d'un bloc à trouver.
    Seek,
    /// Une instruction pour l'interprète.
    Step,
    /// Plus assez de temps pour un bloc entier.
    Late,
}

struct Block { words: Vec<(u32, u32)>, entry: usize }

pub struct Jit {
    code: Zone,
    used: usize,
    leave: usize,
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
const NOW: u32 = 21;
const END: u32 = 22;
const STAMP: u32 = 23;
const YES: u32 = 24;
const TO: u32 = 25;
const PAD: u32 = 26;
const TABLE: u32 = 27;
const ZR: u32 = 31;
/// Ceux qui gardent les registres du jeu le temps d'un bloc.
const POOL: [u32; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 28, 30];

const EQ: u32 = 0;
const NE: u32 = 1;
const HS: u32 = 2;
const VS: u32 = 6;
const HI: u32 = 8;
const LO: u32 = 3;
const GE: u32 = 10;
const LT: u32 = 11;
const GT: u32 = 12;
const LE: u32 = 13;

/// La mémoire ordinaire, vue par le cache.
pub fn covers(pc: u32) -> bool { pc >> 29 != 5 && pc & 0x1FFF_FFFF < 0x80_0000 }
fn word(ram: &[u8], pc: u32) -> u32 { let a = (pc & 0x1F_FFFC) as usize; u32::from_le_bytes([ram[a], ram[a + 1], ram[a + 2], ram[a + 3]]) }

/// Les registres que lit une instruction.
fn reads(i: u32) -> u32 {
    let (s, t) = (1 << (i >> 21 & 31), 1 << (i >> 16 & 31));
    match i >> 26 {
        0 => match i & 63 { 0..=3 => t, 8 | 9 | 17 | 19 => s, 12 | 13 | 16 | 18 => 0, _ => s | t },
        1 | 6..=14 | 32..=38 | 50 | 58 => s,
        4 | 5 | 40..=46 => s | t,
        16 | 18 => if matches!(i >> 21 & 31, 4 | 6) { t } else { 0 },
        _ => 0,
    }
}
/// Une lecture vers ce registre : elle fait perdre celle d'avant.
fn loads(i: u32, r: u32) -> bool { i >> 16 & 31 == r && (matches!(i >> 26, 32 | 33 | 35 | 36 | 37) || matches!(i >> 26, 16 | 18) && matches!(i >> 21 & 31, 0 | 2)) }

/// Un ordre au coprocesseur de géométrie, fait par le même code que l'interprète. Rend l'heure ; 0 si c'est à lui de le faire.
extern "C" fn geometry(c: *mut Ctx, i: u32, now: u64) -> u64 {
    // SAFETY : `go` tient ces deux objets, que le code traduit n'utilise pas pendant l'appel.
    let (cpu, hw) = unsafe { (&mut *(*c).cpu, &mut *(*c).hw) };
    if cpu.sr >> 30 & 1 == 0 { return 0 }
    if i >> 26 != 18 {
        let a = cpu.r[(i >> 21 & 31) as usize].wrapping_add(i as i16 as i32 as u32);
        let p = a & 0x1FFF_FFFF;
        if a & 3 != 0 || p >= 0x80_0000 && p >> 10 != 0x1F80_0000 >> 10 { return 0 }
    }
    hw.now = now + 1;
    let v = cpu.geometry(hw, i);
    // SAFETY : comme plus haut.
    unsafe { (*c).value = v as u64 }
    hw.now
}

impl Jit {
    pub fn new() -> Option<Box<Self>> {
        let mut j = Box::new(Self { code: Zone::new(SIZE)?, used: 0, leave: 0, blocks: vec![], known: HashMap::default(), waiting: HashMap::default(), jumps: Box::new([[!0, 0]; JUMPS]), epoch: 1 });
        j.clear();
        Some(j)
    }
    /// Oublie tout, et remet l'entrée et la sortie au début de la zone.
    fn clear(&mut self) {
        (self.blocks.clear(), self.known.clear(), self.waiting.clear());
        self.jumps.fill([!0, 0]);
        let pairs = [(19, 20), (21, 22), (23, 24), (25, 26), (27, 28), (29, 30)];
        let mut a = vec![0xD101_C3FF]; // sub sp, sp, #112
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA900_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.push(0xF900_33E0); // str x0, [sp, #96]
        let x = |off: usize, to: u32| 0xF940_0000 | (off as u32 / 8) << 10 | to;
        a.extend([x(offset_of!(Ctx, cpu), CPU), x(offset_of!(Ctx, ram), RAM), x(offset_of!(Ctx, pad), PAD), x(offset_of!(Ctx, now), NOW), x(offset_of!(Ctx, end), END), x(offset_of!(Ctx, stamp), STAMP), x(offset_of!(Ctx, jumps), TABLE), 0xD61F_0020]);
        self.leave = a.len();
        // Sortie : la raison est dans w9.
        a.extend([0xF940_33E0, 0xF900_0000 | (offset_of!(Ctx, now) as u32 / 8) << 10 | NOW, 0x2A09_03E0]);
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA940_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.extend([0x9101_C3FF, 0xD65F_03C0]);
        self.code.write(0, &a);
        self.used = a.len();
    }
    /// Le programme a peut-être changé en mémoire.
    pub fn doubt(&mut self) { self.epoch = self.epoch.wrapping_add(1) }

    /// Trouve ou traduit le bloc qui commence à cette adresse.
    fn find(&mut self, ram: &[u8], pc: u32) -> usize {
        // Un bloc et ses sorties tiennent toujours dans cette marge.
        if (self.used + 0x8000) * 4 > SIZE { self.clear() }
        if let Some(list) = self.known.get_mut(&pc) {
            let same = |b: &Block| b.words.iter().all(|(a, w)| word(ram, *a) == *w);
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
        let mut t = Trans { a: vec![self.epoch], base: self.used, leave: self.leave, ram, host: [None; 32], dirty: 0, age: [0; 15], tick: 0, held: 0, later: vec![], cost: 0, worst: 0, pc, slow: None, words: vec![] };
        let mut links = vec![];
        t.block(&mut links);
        let (code, words) = (std::mem::take(&mut t.a), std::mem::take(&mut t.words));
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
    /// Joue à partir de `cpu.pc`, jusqu'au prochain rendez-vous des puces au plus tard.
    pub fn go(&mut self, cpu: &mut Cpu, hw: &mut Hw) -> Stop {
        let pc = cpu.pc;
        // Certains jeux y mettent leur propre réponse aux interruptions sans vider le cache : relu à chaque fois.
        if pc == VECTOR && let Some(l) = self.known.get(&pc) {
            // SAFETY : le mot juste avant l'entrée date le bloc.
            for n in l { unsafe { self.code.code.add(self.blocks[*n as usize].entry - 1).write_volatile(self.epoch.wrapping_sub(1)) } }
        }
        let at = (pc >> 2) as usize % JUMPS;
        let known = self.jumps[at];
        // SAFETY : une adresse gardée dans la table mène à un bloc, daté par le mot qui le précède.
        let entry = if known[0] == pc as u64 && unsafe { *(known[1] as *const u32).sub(1) } == self.epoch { known[1] } else { let e = self.find(&hw.ram, pc); unsafe { self.code.code.add(e) as u64 } };
        self.jumps[at] = [pc as u64, entry];
        let mut c = Ctx { cpu, ram: hw.ram.as_mut_ptr(), pad: hw.pad.as_mut_ptr(), now: hw.now, end: hw.next, stamp: self.epoch as u64, jumps: self.jumps.as_ptr(), hw, value: 0 };
        // SAFETY : code écrit par nous ; il ne touche qu'à `Cpu`, aux deux mémoires (adresses repliées sur leur taille) et à la table des sauts.
        let why = unsafe {
            let f: extern "C" fn(*mut Ctx, *const u32) -> u32 = std::mem::transmute(self.code.code);
            f(&mut c, entry as *const u32)
        };
        hw.now = c.now;
        cpu.resume();
        match why { 0 => Stop::Seek, 1 => Stop::Step, _ => Stop::Late }
    }
}

/// Une sortie écrite après le bloc : où l'on en part, et ce qu'il faut ranger avant.
struct Later { at: Vec<usize>, save: Vec<(u32, u32)>, pc: u32, spent: u32, slot: Option<Next>, pad: Option<Pad> }
/// Avant de sortir : l'adresse est peut-être dans la petite mémoire rapide.
struct Pad { back: usize, whole: bool }
/// Où l'on ira après l'instruction qui suit un saut.
#[derive(Clone, Copy)]
enum Next { Fixed(u32), Either(u32, u32), Register }

struct Trans<'a> {
    a: Vec<u32>, base: usize, leave: usize, ram: &'a [u8],
    /// Registre de l'appareil (rang dans `POOL`) qui garde chaque registre du jeu.
    host: [Option<u8>; 32], dirty: u32, age: [u32; 15], tick: u32, held: u32,
    later: Vec<Later>,
    /// Temps pas encore compté, et au pire depuis le début du bloc.
    cost: u32, worst: u32,
    pc: u32,
    /// Une lecture que l'instruction suivante ne doit pas encore voir ; elle attend dans `cpu.load`.
    slow: Option<u32>,
    words: Vec<(u32, u32)>,
}

const fn reg(r: u32) -> u32 { offset_of!(Cpu, r) as u32 / 4 + r }
const LDR: u32 = 0xB940_0000;
const STR: u32 = 0xB900_0000;

impl Trans<'_> {
    fn put(&mut self, w: u32) { self.a.push(w) }
    fn rrr(&mut self, op: u32, d: u32, n: u32, m: u32) { self.put(op | m << 16 | n << 5 | d) }
    fn at(&self) -> usize { self.base + self.a.len() }

    // --- Registres ---

    fn room(&mut self) -> usize {
        self.tick += 1;
        let free = (0..15).find(|k| !self.host.contains(&Some(*k as u8)) && self.held >> k & 1 == 0);
        let k = free.unwrap_or_else(|| (0..15).filter(|k| self.held >> k & 1 == 0).min_by_key(|k| self.age[*k]).unwrap());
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
        self.dirty |= 1 << r;
        if let Some(k) = self.host[r as usize] { self.tick += 1; self.age[k as usize] = self.tick; self.held |= 1 << k; return POOL[k as usize] }
        // `room` ne doit pas ranger celui-ci, qui n'a pas encore de place.
        self.dirty &= !(1 << r);
        let k = self.room();
        self.dirty |= 1 << r;
        self.host[r as usize] = Some(k as u8);
        POOL[k]
    }
    fn unsaved(&self) -> Vec<(u32, u32)> { (1..32).filter(|r| self.dirty >> r & 1 != 0).map(|r| (r, POOL[self.host[r as usize].unwrap() as usize])).collect() }
    fn save(&mut self) {
        for (r, x) in self.unsaved() { self.put(STR | reg(r) << 10 | CPU << 5 | x) }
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
    fn add_imm(&mut self, d: u32, n: u32, imm: i32) {
        if n == ZR { return self.constant(d, imm as u32) }
        match imm {
            0..=4095 => self.put(0x1100_0000 | (imm as u32) << 10 | n << 5 | d),
            -4095..0 => self.put(0x5100_0000 | (-imm as u32) << 10 | n << 5 | d),
            _ => { self.constant(9, imm as u32); self.rrr(0x0B00_0000, d, n, 9) }
        }
    }
    fn field(&mut self, op: u32, off: usize, x: u32) { self.put(op | (off as u32 / 4) << 10 | CPU << 5 | x) }
    /// Quitte le bloc avant l'instruction en cours si la condition est vraie.
    fn bail(&mut self, cond: u32, slot: Option<Next>) {
        self.later.push(Later { at: vec![self.a.len()], save: self.unsaved(), pc: self.pc, spent: self.cost, slot, pad: None });
        self.put(0x5400_0000 | cond);
    }
    fn spend(&mut self, n: u32) { if n > 0 { self.put(0x9100_0000 | n << 10 | NOW << 5 | NOW) } }
    /// Met l'horloge à l'heure.
    fn clock(&mut self) { let n = std::mem::take(&mut self.cost); self.spend(n) }
    fn leave(&mut self, why: u32) {
        self.put(0x5280_0000 | why << 5 | 9);
        let by = self.leave as i64 - self.at() as i64;
        self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
    }
    fn set_pc(&mut self, pc: u32) { self.constant(10, pc); self.field(STR, offset_of!(Cpu, pc), 10) }
    /// Passe la main à un autre bloc.
    fn onward(&mut self, to: u32, links: &mut Vec<(usize, u32)>) {
        if self.slow.is_none() && covers(to) && to & 3 == 0 {
            links.push((self.at(), to));
            // En attendant, une sortie ordinaire, juste après.
            self.put(0x1400_0001);
        }
        self.set_pc(to);
        self.leave(0);
    }
    /// Va à l'adresse contenue dans `TO`, par la table des derniers sauts.
    fn dynamic(&mut self) {
        if self.slow.is_none() {
            self.put(0xD342_3400 | TO << 5 | 9); // ubfx x9, x25, #2, #12
            self.put(0x8B09_1000 | TABLE << 5 | 10); // add x10, x27, x9, lsl #4
            self.put(0xA940_4140 | 11); // ldp x11, x16, [x10]
            self.rrr(0xEB00_0000, ZR, 11, TO);
            self.put(0x5400_0041); // b.ne +2
            self.put(0xD61F_0200); // br x16
        }
        self.field(STR, offset_of!(Cpu, pc), TO);
        self.leave(0);
    }
    /// Le cache d'instructions : une ligne absente se lit d'un trait.
    fn line(&mut self, first: bool) {
        if !first && self.pc >> 2 & 3 != 0 { return }
        let (i, tag, n) = (self.pc >> 4 & 0xFF, self.pc & 0x1FFF_FFF0, 7 - (self.pc >> 2 & 3));
        let at = offset_of!(Cpu, tags) + i as usize * 4;
        self.field(LDR, at, 9);
        self.constant(10, tag);
        self.rrr(0x6B00_0000, ZR, 9, 10);
        self.put(0x5400_0000 | 3 << 5); // b.eq +3
        self.field(STR, at, 10);
        self.spend(n);
        self.worst += n;
    }

    // --- Lectures en retard d'une instruction ---

    /// La valeur lue est dans `x` ; `after` : ce qui peut suivre, si on le sait.
    fn loaded(&mut self, r: u32, x: u32, after: Option<&[u32]>) {
        // Deux lectures de suite vers le même registre : la première est perdue.
        self.settle(Some(r));
        if r == 0 { return }
        if after.is_some_and(|l| l.iter().all(|i| reads(*i) >> r & 1 == 0 && !loads(*i, r))) {
            let d = self.set(r);
            return self.rrr(0x2A00_0000, d, ZR, x);
        }
        let at = offset_of!(Cpu, load);
        self.constant(9, r);
        (self.field(STR, at, 9), self.field(STR, at + 4, x));
        self.slow = Some(r);
    }
    /// La lecture d'avant arrive, sauf si l'instruction a écrit au même endroit.
    fn settle(&mut self, wrote: Option<u32>) {
        let Some(r) = self.slow.take() else { return };
        let at = offset_of!(Cpu, load);
        if wrote != Some(r) { let d = self.set(r); self.field(LDR, at + 4, d) }
        (self.field(STR, at, ZR), self.field(STR, at + 4, ZR));
    }

    // --- Bloc ---

    fn read(&mut self) -> u32 { let (a, w) = (self.pc, word(self.ram, self.pc)); self.words.push((a, w)); w }
    fn block(&mut self, links: &mut Vec<(usize, u32)>) {
        let start = self.pc;
        // Le bloc est-il à jour ? A-t-on le temps de le finir ?
        self.put(0x18FF_FFE0 | 9); // ldr w9, [pc, #-4]
        self.rrr(0x6B00_0000, ZR, 9, STAMP);
        let old = self.a.len();
        self.put(0x5400_0000 | NE);
        let time = self.a.len();
        (self.put(0), self.put(0xEB00_0000 | END << 16 | 9 << 5 | ZR));
        let late = self.a.len();
        self.put(0x5400_0000 | HS);
        let mut last = 0;
        let mut n = 0;
        loop {
            // Le bloc s'arrête là : au suivant.
            if self.slow.is_none() && (n >= LONG || self.worst > WORST) || !covers(self.pc) {
                // La dernière lecture a compté sur l'instruction qui suit.
                if covers(self.pc) { self.read(); }
                self.save();
                self.clock();
                self.onward(self.pc, links);
                break;
            }
            let i = self.read();
            self.held = 0;
            let before = self.worst;
            self.line(n == 0);
            n += 1;
            if let Some((to, link)) = self.fork(i) {
                self.settle(link);
                (self.cost, self.worst) = (self.cost + 1, self.worst + 1);
                last = self.worst;
                self.pc = self.pc.wrapping_add(4);
                self.held = 0;
                self.line(false);
                let d = self.read();
                let after: Vec<u32> = match to { Next::Fixed(t) => vec![t], Next::Either(t, f) => vec![t, f], Next::Register => vec![] };
                let known = !after.is_empty() && after.iter().all(|t| covers(*t) && t & 3 == 0);
                // Ce qui suit dépend aussi de ces instructions-là.
                let after: Option<Vec<u32>> = known.then(|| after.iter().map(|t| { let w = word(self.ram, *t); self.words.push((*t, w)); w }).collect());
                if self.plain(d, Some(to), after.as_deref()) {
                    self.save();
                    self.clock();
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
                    self.clock();
                    self.pending(to);
                    self.leave(1);
                }
                break;
            }
            let next = self.pc.wrapping_add(4);
            let after = covers(next).then(|| [word(self.ram, next)]);
            if !self.plain(i, None, after.as_ref().map(|a| &a[..])) {
                self.save();
                self.clock();
                self.set_pc(self.pc);
                self.leave(1);
                break;
            }
            last = before;
            self.pc = next;
        }
        // Tout ce qui précède la dernière instruction doit tenir dans le temps qui reste.
        self.a[time] = 0x9100_0000 | last << 10 | NOW << 5 | 9;
        for (k, why) in [(old, 0), (late, 2)] {
            self.a[k] |= ((self.a.len() - k) as u32) << 5;
            self.set_pc(start);
            self.leave(why);
        }
        for l in std::mem::take(&mut self.later) {
            let mut at = l.at;
            if let Some(p) = l.pad {
                let k = at.pop().unwrap();
                self.a[k] |= ((self.a.len() - k) as u32) << 5;
                self.put(0x530A_7C00 | 10 << 5 | 9); // lsr w9, w10, #10
                self.constant(17, 0x1F80_0000 >> 10);
                self.rrr(0x6B00_0000, ZR, 9, 17);
                at.push(self.a.len());
                self.put(0x5400_0000 | NE);
                self.put(if p.whole { 0x121E_1C00 } else { 0x1200_2400 } | 10 << 5 | 10); // and w10, w10, #0x3fc ou #0x3ff
                self.rrr(0x8B00_0000, 10, PAD, 10);
                let by = p.back as i64 - self.at() as i64;
                self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
            }
            for k in at { self.a[k] |= ((self.a.len() - k) as u32) << 5 }
            for (r, x) in l.save { self.put(STR | reg(r) << 10 | CPU << 5 | x) }
            self.spend(l.spent);
            self.pc = l.pc;
            match l.slot { Some(n) => self.pending(n), None => self.set_pc(l.pc) }
            self.leave(1);
        }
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
                self.put(0x1A80_0000 | 10 << 16 | NE << 12 | TO << 5 | TO);
            }
        }
        self.field(STR, offset_of!(Cpu, next), TO);
        self.put(0x5280_0020 | 10);
        self.put(0x3900_0000 | (offset_of!(Cpu, jumped) as u32) << 10 | CPU << 5 | 10);
    }

    /// Un saut : prépare la condition dans `YES` ou l'adresse dans `TO`, dit où l'on va et quel registre reçoit le retour.
    fn fork(&mut self, i: u32) -> Option<(Next, Option<u32>)> {
        let after = self.pc.wrapping_add(4);
        if !covers(after) { return None }
        let (rs, rt) = (i >> 21 & 31, i >> 16 & 31);
        let near = after.wrapping_add((i as i16 as i32 as u32) << 2);
        let far = after & 0xF000_0000 | (i & 0x3FF_FFFF) << 2;
        let back = self.pc.wrapping_add(8);
        let mut link = None;
        let zero = |t: &mut Self, c: u32| { let s = t.get(rs); if s == ZR { t.put(0x6B1F_03FF) } else { t.put(0x7100_001F | s << 5) } t.cset(YES, c) };
        match i >> 26 {
            0 if matches!(i & 63, 8 | 9) => {
                let s = self.get(rs);
                self.rrr(0x2A00_0000, TO, ZR, s);
                if i & 63 == 9 { let r = i >> 11 & 31; self.link(r, back); link = Some(r) }
                return Some((Next::Register, link));
            }
            1 => {
                zero(self, if rt & 1 == 0 { LT } else { GE });
                if rt & 0x1E == 0x10 { self.link(31, back); link = Some(31) }
            }
            2 => return Some((Next::Fixed(far), None)),
            3 => { self.link(31, back); return Some((Next::Fixed(far), Some(31))) }
            4 | 5 => {
                let (s, t) = (self.get(rs), self.get(rt));
                self.rrr(0x6B00_0000, ZR, s, t);
                self.cset(YES, if i >> 26 == 4 { EQ } else { NE });
            }
            6 => zero(self, LE),
            7 => zero(self, GT),
            _ => return None,
        }
        Some((Next::Either(near, back), link))
    }
    fn link(&mut self, r: u32, v: u32) { let d = self.set(r); self.constant(d, v) }

    /// Met dans x10 la place en mémoire d'une adresse ordinaire. `size` 0 : le mot entier autour.
    fn address(&mut self, rs: u32, imm: i32, size: u32, load: bool, slot: Option<Next>) {
        let s = self.get(rs);
        self.add_imm(11, s, imm);
        let mut at = vec![];
        if size > 1 {
            self.put(0x7200_0000 | size.trailing_zeros().wrapping_sub(1) << 10 | 11 << 5 | ZR); // tst w11, #size - 1
            at.push(self.a.len());
            self.put(0x5400_0000 | NE);
        }
        self.put(0x1200_7000 | 11 << 5 | 10); // and w10, w11, #0x1fffffff
        self.put(0x7160_001F | 0x800 << 10 | 10 << 5); // cmp w10, #0x800000
        at.push(self.a.len());
        self.put(0x5400_0000 | HS);
        self.put(if size == 0 { 0x121E_4800 } else { 0x1200_5000 } | 10 << 5 | 10); // and w10, w10, #0x1ffffc ou #0x1fffff
        self.rrr(0x8B00_0000, 10, RAM, 10);
        if load { self.spend(4); self.worst += 4 }
        self.later.push(Later { at, save: self.unsaved(), pc: self.pc, spent: self.cost, slot, pad: Some(Pad { back: self.at(), whole: size == 0 }) });
    }
    /// Attend la fin du calcul en cours.
    fn finish(&mut self) {
        self.cost += 1;
        self.clock();
        self.put(0xF940_0000 | (offset_of!(Cpu, math) as u32 / 8) << 10 | CPU << 5 | 9);
        self.rrr(0xEB00_0000, ZR, NOW, 9);
        self.put(0x9A80_0000 | 9 << 16 | HI << 12 | NOW << 5 | NOW); // csel now, now, x9, hi
        self.worst += 37;
    }
    /// Le résultat sera prêt dans `w9` cycles, comptés à partir de celui-ci.
    fn busy(&mut self) {
        self.put(0x9100_0000 | (self.cost + 1) << 10 | NOW << 5 | 10);
        self.rrr(0x8B00_0000, 9, 10, 9);
        self.put(0xF900_0000 | (offset_of!(Cpu, math) as u32 / 8) << 10 | CPU << 5 | 9);
    }

    /// Traduit une instruction sans saut ; faux si elle est pour l'interprète. Compte son temps.
    fn plain(&mut self, i: u32, slot: Option<Next>, after: Option<&[u32]>) -> bool {
        self.held = 0;
        let (rs, rt, rd, sa) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let imm = i as i16 as i32;
        let (hi, lo) = (offset_of!(Cpu, hi), offset_of!(Cpu, lo));
        let mut wrote = None;
        match i >> 26 {
            0 => match i & 63 {
                0 if rd == 0 => {}
                k @ (0 | 2 | 3) => {
                    let (t, d) = (self.get(rt), self.set(rd));
                    self.put(match k { 0 => 0x5300_0000 | (32 - sa & 31) << 16 | (31 - sa) << 10, 2 => 0x5300_7C00 | sa << 16, _ => 0x1300_7C00 | sa << 16 } | t << 5 | d);
                    wrote = Some(rd);
                }
                k @ (4 | 6 | 7) => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(match k { 4 => 0x1AC0_2000, 6 => 0x1AC0_2400, _ => 0x1AC0_2800 }, d, t, s); wrote = Some(rd) }
                k @ (16 | 18) => { self.finish(); let d = self.set(rd); self.field(LDR, if k == 16 { hi } else { lo }, d); self.settle(Some(rd)); return true }
                k @ (17 | 19) => { let s = self.get(rs); self.field(STR, if k == 17 { hi } else { lo }, s) }
                k @ (24 | 25) => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if k == 24 { 0x9B20_7C00 } else { 0x9BA0_7C00 }, 9, s, t);
                    self.field(STR, lo, 9);
                    self.put(0xD360_FC00 | 9 << 5 | 9); // lsr x9, x9, #32
                    self.field(STR, hi, 9);
                    // Plus le nombre est petit, plus vite c'est fait.
                    if k == 24 { self.put(0x4A80_7C00 | s << 16 | s << 5 | 9) } else { self.rrr(0x2A00_0000, 9, ZR, s) }
                    self.put(0x5AC0_1000 | 9 << 5 | 9); // clz w9, w9
                    (self.constant(10, 13), self.constant(11, 9), self.constant(17, 6));
                    self.put(0x7100_001F | 11 << 10 | 9 << 5);
                    self.put(0x1A80_0000 | 10 << 16 | HI << 12 | 11 << 5 | 10);
                    self.put(0x7100_001F | 20 << 10 | 9 << 5);
                    self.put(0x1A80_0000 | 10 << 16 | HI << 12 | 17 << 5 | 9);
                    self.busy();
                }
                k @ (26 | 27) => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if k == 26 { 0x1AC0_0C00 } else { 0x1AC0_0800 }, 9, s, t);
                    self.put(0x1B00_8000 | t << 16 | s << 10 | 9 << 5 | 10); // msub w10, w9, wt, ws
                    // Diviser par zéro donne 1 ou -1.
                    self.put(0x1280_0000 | 11);
                    if k == 26 {
                        self.rrr(0x6B00_0000, ZR, s, ZR);
                        self.put(0x5A80_0400 | 11 << 16 | GE << 12 | 11 << 5 | 11); // csneg w11, w11, w11, ge
                    }
                    self.rrr(0x6B00_0000, ZR, t, ZR);
                    self.put(0x1A80_0000 | 9 << 16 | EQ << 12 | 11 << 5 | 9);
                    (self.field(STR, lo, 9), self.field(STR, hi, 10));
                    self.constant(9, 36);
                    self.busy();
                }
                k @ (32 | 34) => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if k == 32 { 0x2B00_0000 } else { 0x6B00_0000 }, 9, s, t);
                    self.bail(VS, slot);
                    let d = self.set(rd);
                    self.rrr(0x2A00_0000, d, ZR, 9);
                    wrote = Some(rd);
                }
                k @ (33 | 35 | 36 | 37 | 38 | 39) => {
                    let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd));
                    self.rrr(match k { 33 => 0x0B00_0000, 35 => 0x4B00_0000, 36 => 0x0A00_0000, 38 => 0x4A00_0000, _ => 0x2A00_0000 }, d, s, t);
                    if k == 39 { self.rrr(0x2A20_0000, d, ZR, d) }
                    wrote = Some(rd);
                }
                k @ (42 | 43) => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(0x6B00_0000, ZR, s, t); self.cset(d, if k == 42 { LT } else { LO }); wrote = Some(rd) }
                _ => return false,
            },
            8 => {
                let s = self.get(rs);
                self.constant(9, imm as u32);
                self.rrr(0x2B00_0000, 9, s, 9);
                self.bail(VS, slot);
                let d = self.set(rt);
                self.rrr(0x2A00_0000, d, ZR, 9);
                wrote = Some(rt);
            }
            9 => { let (s, d) = (self.get(rs), self.set(rt)); self.add_imm(d, s, imm); wrote = Some(rt) }
            10 | 11 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, imm as u32); self.rrr(0x6B00_0000, ZR, s, 9); self.cset(d, if i >> 26 == 10 { LT } else { LO }); wrote = Some(rt) }
            12..=14 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, i & 0xFFFF); self.rrr([0x0A00_0000, 0x2A00_0000, 0x4A00_0000][(i >> 26) as usize - 12], d, s, 9); wrote = Some(rt) }
            15 => { let d = self.set(rt); self.constant(d, i << 16); wrote = Some(rt) }
            18 | 50 | 58 => {
                self.save();
                // Le travail est fait par une fonction ordinaire : seuls x19 à x30 lui survivent.
                self.put(0xF940_33E0); // ldr x0, [sp, #96]
                self.constant(1, i);
                self.put(0x9100_0000 | self.cost << 10 | NOW << 5 | 2);
                let f = geometry as extern "C" fn(*mut Ctx, u32, u64) -> u64 as usize as u64;
                for k in 0..4u32 { self.put(if k == 0 { 0xD280_0000 } else { 0xF280_0000 } | k << 21 | ((f >> (k * 16)) as u32 & 0xFFFF) << 5 | 9) }
                self.put(0xD63F_0120); // blr x9
                self.host = std::array::from_fn(|r| self.host[r].filter(|k| POOL[*k as usize] == 28));
                self.later.push(Later { at: vec![self.a.len()], save: vec![], pc: self.pc, spent: self.cost, slot, pad: None });
                self.put(0xB400_0000); // cbz x0
                self.rrr(0xAA00_0000, NOW, ZR, 0);
                self.cost = 0;
                self.worst += 60;
                if i >> 26 == 18 && matches!(rs, 0 | 2) {
                    self.put(0xF940_33E0);
                    self.put(0xF940_0000 | (offset_of!(Ctx, value) as u32 / 8) << 10 | 11);
                    self.loaded(rt, 11, after);
                } else { self.settle(None) }
                return true;
            }
            op @ (32 | 33 | 35 | 36 | 37) => {
                self.address(rs, imm, match op { 32 | 36 => 1, 33 | 37 => 2, _ => 4 }, true, slot);
                self.put(match op { 32 => 0x39C0_0000, 33 => 0x79C0_0000, 35 => 0xB940_0000, 36 => 0x3940_0000, _ => 0x7940_0000 } | 10 << 5 | 11);
                self.cost += 1;
                self.worst += 1;
                self.loaded(rt, 11, after);
                return true;
            }
            op @ (34 | 38) => {
                // Si la lecture d'avant attend encore le même registre, c'est elle que l'on complète.
                if self.slow == Some(rt) { return false }
                self.address(rs, imm, 0, true, slot);
                let old = self.get(rt);
                self.put(LDR | 10 << 5 | 10);
                self.put(0x531D_0400 | 11 << 5 | 9); // ubfiz w9, w11, #3, #2
                if op == 34 {
                    self.put(0x521D_0400 | 9 << 5 | 17); // eor w17, w9, #24
                    self.rrr(0x1AC0_2000, 10, 10, 17);
                    self.constant(17, 0xFF_FFFF);
                    self.rrr(0x1AC0_2400, 17, 17, 9);
                    self.rrr(0x0A00_0000, 17, old, 17);
                } else {
                    self.rrr(0x1AC0_2400, 10, 10, 9);
                    self.put(0x1280_0000 | 17);
                    self.rrr(0x1AC0_2400, 17, 17, 9);
                    self.rrr(0x0A20_0000, 17, old, 17);
                }
                self.rrr(0x2A00_0000, 11, 17, 10);
                self.cost += 1;
                self.worst += 1;
                self.loaded(rt, 11, after);
                return true;
            }
            op @ (40 | 41 | 43) => {
                self.address(rs, imm, match op { 40 => 1, 41 => 2, _ => 4 }, false, slot);
                let t = self.get(rt);
                self.put(match op { 40 => 0x3900_0000, 41 => 0x7900_0000, _ => STR } | 10 << 5 | t);
            }
            op @ (42 | 46) => {
                self.address(rs, imm, 0, false, slot);
                let t = self.get(rt);
                self.put(0x531D_0400 | 11 << 5 | 9);
                if op == 42 { self.put(0x521D_0400 | 9 << 5 | 9) }
                let shift = if op == 42 { 0x1AC0_2400 } else { 0x1AC0_2000 };
                self.put(0x1280_0000 | 17);
                self.rrr(shift, 17, 17, 9);
                self.rrr(shift, 9, t, 9);
                self.put(LDR | 10 << 5 | 11);
                self.rrr(0x0A20_0000, 11, 11, 17);
                self.rrr(0x2A00_0000, 11, 11, 9);
                self.put(STR | 10 << 5 | 11);
            }
            _ => return false,
        }
        self.cost += 1;
        self.worst += 1;
        self.settle(wrote);
        true
    }
}
