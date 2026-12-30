//! Traduit le programme du jeu en instructions de l'appareil (ARM 64 bits), bloc par bloc.
//!
//! Seules les instructions courantes sont traduites ; tout le reste (exceptions, puces, pages) rend
//! la main à l'interprète de `cpu.rs`. Le temps est compté exactement comme lui : les deux donnent
//! le même jeu, au cycle près.
//!
//! Un programme qui change en mémoire est remarqué comme sur la console : quand le jeu vide son
//! cache d'instructions, et par prudence à chaque image et à chaque chargement de cartouche. Les
//! blocs sont alors comparés à la mémoire avant de resservir.

use crate::cpu::{Cpu, STATUS};
use crate::ram::Ram;
use std::collections::HashMap as Map;
use std::hash::{BuildHasherDefault, Hasher};
use std::mem::offset_of;

const SIZE: usize = 32 << 20;
const JUMPS: usize = 4096;
/// Instructions du jeu par bloc, au plus.
const LONG: usize = 64;

/// Mélange rapide : les clés sont des adresses, personne ne les choisit pour nous nuire.
#[derive(Default)]
struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 32 }
    fn write(&mut self, b: &[u8]) { for v in b { self.write_u32(*v as u32) } }
    fn write_u32(&mut self, v: u32) { self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x517C_C1B7_2722_0A95) }
}
type HashMap<V> = Map<(u32, u32), V, BuildHasherDefault<Quick>>;

/// Ce que le code traduit reçoit et rend.
#[repr(C)]
pub struct Ctx {
    cpu: *mut Cpu, ram: *const u8, now: u64, end: u64,
    /// Bas : époque des blocs ; haut : époque des adresses.
    stamp: u64, top: u32, guard: u32, wide: u32, _pad: u32, jumps: *const [u64; 2],
}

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

struct Block { words: Vec<u32>, entry: usize }

pub struct Jit {
    code: *mut u32,
    used: usize,
    leave: usize,
    blocks: Vec<Block>,
    /// Par mode et par adresse en mémoire : les versions connues, la plus récente en premier.
    known: HashMap<Vec<u32>>,
    /// Sauts écrits vers un bloc qui n'existait pas encore.
    waiting: HashMap<Vec<usize>>,
    jumps: Box<[[u64; 2]; JUMPS]>,
    epoch: u32,
    places: u32,
    pace: u64,
    /// Pages de la mémoire qui contiennent du code traduit.
    pages: Box<[bool; 2048]>,
}
// SAFETY : le code et les tables n'appartiennent qu'à lui.
unsafe impl Send for Jit {}

unsafe extern "C" {
    fn mmap(a: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn munmap(a: *mut u8, n: usize) -> i32;
}

impl Drop for Jit {
    // SAFETY : la zone réservée par `new`.
    fn drop(&mut self) { unsafe { munmap(self.code.cast(), SIZE); } }
}

// Registres de l'appareil au rôle fixe.
const CPU: u32 = 19;
const RAM: u32 = 20;
const NOW: u32 = 21;
const END: u32 = 22;
const STAMP: u32 = 23;
const YES: u32 = 24;
const TO: u32 = 25;
const TOP: u32 = 26;
const GUARD: u32 = 27;
const WIDE: u32 = 28;
const TABLE: u32 = 29;
const ZR: u32 = 31;
/// Ceux qui gardent les registres du jeu le temps d'un bloc.
const POOL: [u32; 14] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14, 15, 30];

const EQ: u32 = 0;
const NE: u32 = 1;
const LO: u32 = 3;
const HS: u32 = 2;
const MI: u32 = 4;
const VS: u32 = 6;
const VC: u32 = 7;
const LS: u32 = 9;
const GE: u32 = 10;
const LT: u32 = 11;
const GT: u32 = 12;
const LE: u32 = 13;

impl Jit {
    pub fn new() -> Option<Box<Self>> {
        // SAFETY : demande une zone neuve ; -1 en cas de refus.
        let p = unsafe { mmap(std::ptr::null_mut(), SIZE, 7, 0x22, -1, 0) };
        if p as isize == -1 { return None }
        let mut j = Box::new(Self {
            code: p.cast(), used: 0, leave: 0, blocks: vec![], known: HashMap::default(), waiting: HashMap::default(), jumps: Box::new([[!0, 0]; JUMPS]), epoch: 1, places: 1, pace: 0, pages: Box::new([false; 2048]),
        });
        j.clear();
        Some(j)
    }
    /// Oublie tout, et remet l'entrée et la sortie au début de la zone.
    fn clear(&mut self) {
        (self.used, self.places) = (0, self.places.wrapping_add(1));
        (self.blocks.clear(), self.known.clear(), self.waiting.clear());
        self.jumps.fill([!0, 0]);
        self.pages.fill(false);
        let pairs = [(19, 20), (21, 22), (23, 24), (25, 26), (27, 28), (29, 30)];
        let mut a = vec![0xD101_C3FF]; // sub sp, sp, #112
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA900_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.push(0xF900_33E0); // str x0, [sp, #96]
        let x = |off: usize, to: u32| 0xF940_0000 | (off as u32 / 8) << 10 | to;
        let w = |off: usize, to: u32| 0xB940_0000 | (off as u32 / 4) << 10 | to;
        a.extend([x(offset_of!(Ctx, cpu), CPU), x(offset_of!(Ctx, ram), RAM), x(offset_of!(Ctx, now), NOW), x(offset_of!(Ctx, end), END), x(offset_of!(Ctx, stamp), STAMP),
            w(offset_of!(Ctx, top), TOP), w(offset_of!(Ctx, guard), GUARD), w(offset_of!(Ctx, wide), WIDE), x(offset_of!(Ctx, jumps), TABLE), 0xD61F_0020]);
        self.leave = a.len();
        // Sortie : la raison est dans w9.
        a.extend([0xF940_33E0, 0xF900_0000 | (offset_of!(Ctx, now) as u32 / 8) << 10 | NOW, 0x2A09_03E0]);
        for (k, (x, y)) in pairs.into_iter().enumerate() { a.push(0xA940_0000 | (k as u32 * 2) << 15 | y << 10 | 31 << 5 | x) }
        a.extend([0x9101_C3FF, 0xD65F_03C0]);
        self.write(0, &a);
        self.used = a.len();
    }
    fn write(&mut self, at: usize, code: &[u32]) {
        assert!((at + code.len()) * 4 <= SIZE);
        // SAFETY : dans la zone, vérifié juste au-dessus ; aucun autre fil ne l'exécute.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), self.code.add(at), code.len()) }
        self.fresh(at, code.len());
    }
    /// Le processeur doit relire ce code.
    #[cfg(target_arch = "aarch64")]
    fn fresh(&self, at: usize, n: usize) {
        // SAFETY : entretien des caches sur notre zone, sans effet sur le contenu. Aucune ligne ne fait moins de 16 octets.
        unsafe {
            let (a, b) = (self.code.add(at) as usize & !15, self.code.add(at + n) as usize);
            for p in (a..b).step_by(16) { std::arch::asm!("dc cvau, {}", in(reg) p) }
            std::arch::asm!("dsb ish");
            for p in (a..b).step_by(16) { std::arch::asm!("ic ivau, {}", in(reg) p) }
            std::arch::asm!("dsb ish", "isb");
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    fn fresh(&self, _: usize, _: usize) {}

    /// Le programme a peut-être changé en mémoire.
    pub fn doubt(&mut self) { self.epoch = self.epoch.wrapping_add(1) }
    /// Un morceau de la mémoire a été récrit : cela ne compte que s'il touche à du code connu.
    pub fn touched(&mut self, pa: u32, n: u32) {
        if n > 0 && (pa >> 12..=(pa + n - 1) >> 12).any(|p| self.pages.get(p as usize).is_some_and(|p| *p)) { self.doubt() }
    }
    /// Ces adresses mènent peut-être ailleurs.
    pub fn turned(&mut self, a: u32, n: u32) {
        if n == !0 { return self.moved() }
        for s in self.jumps.iter_mut() { if (s[0] as u32).wrapping_sub(a) < n { *s = [!0, 0] } }
    }
    /// Une même adresse mène peut-être ailleurs.
    pub fn moved(&mut self) { self.places = self.places.wrapping_add(1) }

    fn mode(cpu: &Cpu) -> u32 { (cpu.c[STATUS] >> 26 & 1 | (cpu.c[STATUS] >> 29 & 1) << 1) as u32 }

    /// Trouve ou traduit le bloc qui commence à cette adresse, en mémoire à `pa`.
    fn find(&mut self, cpu: &Cpu, ram: &Ram, pc: u32, pa: u32) -> usize {
        if self.pace != cpu.pace { self.clear(); self.pace = cpu.pace }
        // Un bloc et ses sorties tiennent toujours dans cette marge.
        if (self.used + 0x8000) * 4 > SIZE { self.clear() }
        // Une même mémoire vue à deux adresses a des sauts différents.
        let key = (Self::mode(cpu) | pc & 0xFFFF_F000, pa);
        if let Some(list) = self.known.get_mut(&key) {
            let same = |b: &Block| b.words.iter().enumerate().all(|(i, w)| ram.r32(pa + i as u32 * 4) == *w);
            if let Some(k) = list.iter().position(|n| same(&self.blocks[*n as usize])) {
                let n = list.remove(k);
                list.insert(0, n);
                let entry = self.blocks[n as usize].entry;
                // SAFETY : le mot juste avant l'entrée date le bloc.
                unsafe { self.code.add(entry - 1).write_volatile(self.epoch) }
                return entry;
            }
            if list.len() > 8 { list.truncate(4) }
        }
        let entry = self.used + 1;
        let mut t = Trans { a: vec![self.epoch], base: self.used, leave: self.leave, host: [None; 32], dirty: 0, age: [0; 14], tick: 0, held: 0, later: vec![], cost: 0, pc, pace: cpu.pace, fr: key.0 & 1 != 0, fpu: key.0 & 2 != 0 };
        let mut links = vec![];
        let words = t.block(ram, pa, &mut links);
        let code = std::mem::take(&mut t.a);
        self.write(entry - 1, &code);
        self.used += code.len();
        for (at, to) in links {
            let to_pa = if to >> 12 == pc >> 12 { pa & !0xFFF | to & 0xFFF } else { to & 0x1FFF_FFFF };
            let k = (key.0 & 3 | to & 0xFFFF_F000, to_pa);
            match self.known.get(&k).map(|l| self.blocks[l[0] as usize].entry) { Some(e) => self.link(at, e), None => self.waiting.entry(k).or_default().push(at) }
        }
        let n = self.blocks.len() as u32;
        self.blocks.push(Block { words, entry });
        if let Some(p) = self.pages.get_mut((pa >> 12) as usize) { *p = true }
        self.known.entry(key).or_default().insert(0, n);
        for at in self.waiting.remove(&key).unwrap_or_default() { self.link(at, entry) }
        entry
    }
    fn link(&mut self, at: usize, to: usize) { self.write(at, &[0x1400_0000 | (to as i64 - at as i64) as u32 & 0x3FF_FFFF]) }

    /// Joue à partir de `cpu.pc`, qui se trouve en mémoire à `pa`.
    pub fn go(&mut self, cpu: &mut Cpu, ram: &Ram, pa: u32, now: &mut u64, end: u64, top: u32, guard: (u32, u32)) -> Stop {
        let known = self.jumps[(cpu.pc >> 2) as usize % JUMPS];
        let ready = known[0] == (self.places as u64) << 32 | cpu.pc as u64 && self.pace == cpu.pace;
        // SAFETY : une adresse gardée dans la table mène à un bloc, daté par le mot qui le précède.
        let entry = if ready && unsafe { *(known[1] as *const u32).sub(1) } == self.epoch { (known[1] as usize - self.code as usize) / 4 } else { self.find(cpu, ram, cpu.pc, pa) };
        let slot = &mut self.jumps[(cpu.pc >> 2) as usize % JUMPS];
        // SAFETY : l'entrée est dans la zone.
        *slot = [(self.places as u64) << 32 | cpu.pc as u64, unsafe { self.code.add(entry) } as u64];
        let mut c = Ctx { cpu, ram: ram.0.start(), now: *now, end, stamp: (self.places as u64) << 32 | self.epoch as u64, top, guard: guard.0, wide: guard.1, _pad: 0, jumps: self.jumps.as_ptr() };
        // SAFETY : code écrit par nous ; il ne touche qu'à `Cpu`, à la mémoire du jeu sous `top`, et à la table des sauts.
        let why = unsafe {
            let f: extern "C" fn(*mut Ctx, *const u32) -> u32 = std::mem::transmute(self.code);
            f(&mut c, self.code.add(entry))
        };
        *now = c.now;
        match why { 0 => Stop::Seek, 1 => Stop::Step, _ => Stop::Late }
    }
}

/// Une sortie écrite après le bloc : où l'on en part, et ce qu'il faut ranger avant.
struct Later { at: usize, save: Vec<(u32, u32)>, pc: u32, spent: u32, why: u32, slot: Option<Next> }
/// Où l'on ira après l'instruction qui suit un saut.
#[derive(Clone, Copy)]
enum Next { Fixed(u32), Either(u32, u32), Register }

struct Trans {
    a: Vec<u32>, base: usize, leave: usize,
    /// Registre de l'appareil (rang dans `POOL`) qui garde chaque registre du jeu.
    host: [Option<u8>; 32], dirty: u32, age: [u32; 14], tick: u32, held: u32,
    later: Vec<Later>, cost: u32, pc: u32, pace: u64, fr: bool, fpu: bool,
}

const fn reg(r: usize) -> u32 { offset_of!(Cpu, r) as u32 + r as u32 * 8 }

impl Trans {
    fn put(&mut self, w: u32) { self.a.push(w) }
    fn rrr(&mut self, op: u32, d: u32, n: u32, m: u32) { self.put(op | m << 16 | n << 5 | d) }
    fn at(&self) -> usize { self.base + self.a.len() }

    // --- Registres ---

    fn room(&mut self) -> usize {
        self.tick += 1;
        let free = (0..14).find(|k| !self.host.contains(&Some(*k as u8)) && self.held >> k & 1 == 0);
        let k = free.unwrap_or_else(|| (0..14).filter(|k| self.held >> k & 1 == 0).min_by_key(|k| self.age[*k]).unwrap());
        if let Some(r) = self.host.iter().position(|h| *h == Some(k as u8)) {
            if self.dirty >> r & 1 != 0 { self.put(0xF900_0000 | reg(r) / 8 << 10 | CPU << 5 | POOL[k]); self.dirty &= !(1 << r) }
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
        self.put(0xF940_0000 | reg(r as usize) / 8 << 10 | CPU << 5 | POOL[k]);
        self.host[r as usize] = Some(k as u8);
        POOL[k]
    }
    /// Un registre du jeu, sur le point d'être écrit.
    fn set(&mut self, r: u32) -> u32 {
        if r == 0 { return 16 }
        self.dirty |= 1 << r;
        if let Some(k) = self.host[r as usize] { self.tick += 1; self.age[k as usize] = self.tick; self.held |= 1 << k; return POOL[k as usize] }
        // `room` ne doit pas ranger celui-ci, qui n'a pas encore de place.
        let k = self.room();
        self.host[r as usize] = Some(k as u8);
        POOL[k]
    }
    fn unsaved(&self) -> Vec<(u32, u32)> { (1..32).filter(|r| self.dirty >> r & 1 != 0).map(|r| (r, POOL[self.host[r as usize].unwrap() as usize])).collect() }
    fn save(&mut self) {
        for (r, x) in self.unsaved() { self.put(0xF900_0000 | reg(r as usize) / 8 << 10 | CPU << 5 | x) }
        self.dirty = 0;
    }

    // --- Petits outils ---

    fn constant(&mut self, d: u32, v: u64) {
        let n = !v;
        if v < 0x1_0000 { return self.put(0xD280_0000 | (v as u32) << 5 | d) }
        if n < 0x1_0000 { return self.put(0x9280_0000 | (n as u32) << 5 | d) }
        if v as i32 as i64 as u64 == v && v >> 63 != 0 {
            self.put(0x92A0_0000 | (n as u32 >> 16 & 0xFFFF) << 5 | d);
            if v as u16 != 0xFFFF { self.put(0xF280_0000 | (v as u32 & 0xFFFF) << 5 | d) }
            return;
        }
        let mut first = true;
        for k in 0..4 {
            let p = (v >> (k * 16)) as u32 & 0xFFFF;
            if p != 0 { self.put(if first { 0xD280_0000 } else { 0xF280_0000 } | k << 21 | p << 5 | d); first = false }
        }
    }
    fn sxtw(&mut self, d: u32, n: u32) { self.put(0x9340_7C00 | n << 5 | d) }
    fn cset(&mut self, d: u32, c: u32) { self.put(0x1A9F_07E0 | (c ^ 1) << 12 | d) }
    /// d = n + imm, sur 32 bits.
    fn add_imm(&mut self, d: u32, n: u32, imm: i32) {
        if n == ZR { return self.constant(d, imm as i64 as u64) }
        match imm {
            0..=4095 => self.put(0x1100_0000 | (imm as u32) << 10 | n << 5 | d),
            -4095..0 => self.put(0x5100_0000 | (-imm as u32) << 10 | n << 5 | d),
            _ => { self.constant(9, imm as i64 as u64); self.rrr(0x0B00_0000, d, n, 9) }
        }
    }
    /// Quitte le bloc avant l'instruction en cours si la condition est vraie.
    fn bail(&mut self, cond: u32, slot: Option<Next>) {
        self.later.push(Later { at: self.a.len(), save: self.unsaved(), pc: self.pc, spent: self.cost, why: 1, slot });
        self.put(0x5400_0000 | cond);
    }
    fn word(&mut self, off: usize, x: u32) { self.put(0xB900_0000 | (off as u32 / 4) << 10 | CPU << 5 | x) }
    fn spend(&mut self, n: u32) { if n > 0 { self.put(0x9100_0000 | n << 10 | NOW << 5 | NOW) } }
    fn leave(&mut self, why: u32) {
        self.put(0x5280_0000 | why << 5 | 9);
        let by = self.leave as i64 - self.at() as i64;
        self.put(0x1400_0000 | by as u32 & 0x3FF_FFFF);
    }
    fn set_pc(&mut self, pc: u32) {
        self.constant(10, pc as u64);
        self.word(offset_of!(Cpu, pc), 10);
        self.constant(10, pc.wrapping_add(4) as u64);
        self.word(offset_of!(Cpu, next), 10);
    }
    /// Passe la main à un autre bloc.
    fn onward(&mut self, to: u32, links: &mut Vec<(usize, u32)>) {
        // Dans la même page, ou là où l'adresse suffit à trouver la mémoire.
        if to >> 12 == self.pc >> 12 || (to >> 30 == 2 && self.pc >> 30 == 2) {
            links.push((self.at(), to));
            // En attendant, une sortie ordinaire, juste après.
            self.put(0x1400_0001);
            self.set_pc(to);
            self.leave(0);
        } else {
            self.constant(TO, to as u64);
            self.dynamic();
        }
    }
    /// Va à l'adresse contenue dans `TO`, par la table des derniers sauts.
    fn dynamic(&mut self) {
        self.put(0xD342_3400 | TO << 5 | 9); // ubfx x9, x25, #2, #12
        self.put(0x8B09_1000 | TABLE << 5 | 10); // add x10, x29, x9, lsl #4
        self.put(0xA940_4140 | 11); // ldp x11, x16, [x10]
        self.put(0x9260_7C00 | STAMP << 5 | 9); // and x9, x23, #0xffffffff00000000
        self.rrr(0xAA00_0000, 9, 9, TO);
        self.rrr(0xEB00_0000, ZR, 11, 9);
        self.put(0x5400_0041); // b.ne +2
        self.put(0xD61F_0200); // br x16
        self.word(offset_of!(Cpu, pc), TO);
        self.put(0x1100_1000 | TO << 5 | 10);
        self.word(offset_of!(Cpu, next), 10);
        self.leave(0);
    }

    // --- Bloc ---

    fn block(&mut self, ram: &Ram, pa: u32, links: &mut Vec<(usize, u32)>) -> Vec<u32> {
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
        let mut words = vec![];
        let mut last = 0;
        let page = start >> 12;
        loop {
            // Le bloc s'arrête là : au suivant.
            if self.pc >> 12 != page || words.len() >= LONG {
                self.save();
                self.spend(self.cost);
                let to = self.pc;
                self.pc = start;
                self.onward(to, links);
                break;
            }
            let i = ram.r32(pa + words.len() as u32 * 4);
            let before = self.cost;
            self.held = 0;
            if let Some(to) = self.fork(i) {
                let d = ram.r32(pa + words.len() as u32 * 4 + 4);
                words.push(i);
                self.cost += self.pace as u32;
                last = self.cost;
                self.held = 0;
                let (at, spent) = (self.pc, self.cost);
                let likely = matches!(i >> 26, 20..=23) || i >> 26 == 1 && i >> 17 & 1 != 0 || i >> 26 == 17 && i >> 17 & 1 != 0;
                let after = at.wrapping_add(8);
                let mut skip = None;
                if likely {
                    // Sans le saut, l'instruction suivante ne se fait pas. Rien n'est à ranger de plus : l'état est figé ici.
                    self.save();
                    skip = Some((self.a.len(), self.host));
                    self.put(0x3400_0000 | YES);
                }
                self.pc = at.wrapping_add(4);
                words.push(d);
                let to = if likely { match to { Next::Either(t, _) => Next::Fixed(t), n => n } } else { to };
                if self.plain(d, Some(to)) {
                    self.save();
                    self.spend(self.cost);
                    self.pc = at;
                    match to {
                        Next::Fixed(t) => self.onward(t, links),
                        Next::Register => self.dynamic(),
                        Next::Either(t, _) => {
                            let k = self.a.len();
                            self.put(0x3400_0000 | YES);
                            self.onward(t, links);
                            self.a[k] |= ((self.a.len() - k) as u32) << 5;
                            self.onward(after, links);
                        }
                    }
                } else {
                    // L'instruction suivante est pour l'interprète.
                    (self.cost, self.pc) = (spent, at.wrapping_add(4));
                    self.save();
                    self.spend(spent);
                    self.pending(to);
                    self.leave(1);
                    self.pc = at;
                }
                if let Some((k, _)) = skip {
                    self.a[k] |= ((self.a.len() - k) as u32) << 5;
                    self.spend(spent);
                    self.onward(after, links);
                }
                break;
            }
            if !self.plain(i, None) {
                self.cost = before;
                self.save();
                self.spend(before);
                let to = self.pc;
                self.set_pc(to);
                self.leave(1);
                // Un bloc vide se compare aussi à son instruction.
                words.push(i);
                break;
            }
            last = before;
            words.push(i);
            self.pc = self.pc.wrapping_add(4);
        }
        // Tout ce qui précède la dernière instruction doit tenir dans le temps qui reste.
        self.a[time] = 0x9100_0000 | last << 10 | NOW << 5 | 9;
        for (k, why) in [(old, 0), (late, 2)] {
            self.a[k] |= ((self.a.len() - k) as u32) << 5;
            self.set_pc(start);
            self.leave(why);
        }
        for l in std::mem::take(&mut self.later) {
            self.a[l.at] |= ((self.a.len() - l.at) as u32) << 5;
            for (r, x) in l.save { self.put(0xF900_0000 | reg(r as usize) / 8 << 10 | CPU << 5 | x) }
            self.spend(l.spent);
            match l.slot {
                Some(n) => { self.pc = l.pc; self.pending(n) }
                None => self.set_pc(l.pc),
            }
            self.leave(l.why);
        }
        words
    }
    /// Note l'état entre un saut et l'instruction qui le suit, à `self.pc`.
    fn pending(&mut self, n: Next) {
        self.constant(10, self.pc as u64);
        self.word(offset_of!(Cpu, pc), 10);
        match n {
            Next::Fixed(t) => { self.constant(TO, t as u64) }
            Next::Register => {}
            Next::Either(t, f) => {
                (self.constant(TO, t as u64), self.constant(10, f as u64));
                self.put(0x7100_001F | YES << 5);
                self.put(0x1A80_0000 | 10 << 16 | NE << 12 | TO << 5 | TO);
            }
        }
        self.word(offset_of!(Cpu, next), TO);
        self.put(0x5280_0020 | 10);
        self.put(0x3900_0000 | (offset_of!(Cpu, jumped) as u32) << 10 | CPU << 5 | 10);
    }

    /// Un saut : prépare la condition dans `YES` ou l'adresse dans `TO`, et dit où l'on va.
    fn fork(&mut self, i: u32) -> Option<Next> {
        let after = self.pc.wrapping_add(4);
        // À la fin d'une page, l'instruction suivante est ailleurs.
        if after >> 12 != self.pc >> 12 { return None }
        let (rs, rt) = (i >> 21 & 31, i >> 16 & 31);
        let near = after.wrapping_add((i as i16 as i32 as u32) << 2);
        let far = after & 0xF000_0000 | (i & 0x3FF_FFFF) << 2;
        let op = i >> 26;
        // Tourner sur place : l'interprète saute l'attente.
        if op != 0 && (if op == 2 || op == 3 { far } else { near }) == self.pc { return None }
        let zero = |t: &mut Self, c: u32| { let s = t.get(rs); t.put(0xF100_001F | s << 5); if s == ZR { *t.a.last_mut().unwrap() = 0xEB1F_03FF } t.cset(YES, c) };
        match op {
            0 if matches!(i & 63, 8 | 9) => {
                let s = self.get(rs);
                self.rrr(0x2A00_0000, TO, ZR, s);
                if i & 63 == 9 { let d = self.set(i >> 11 & 31); self.constant(d, self.pc.wrapping_add(8) as i32 as i64 as u64) }
                return Some(Next::Register);
            }
            1 => match rt { 0 | 2 => zero(self, LT), 1 | 3 => zero(self, GE), _ => return None },
            2 => return Some(Next::Fixed(far)),
            3 => { let d = self.set(31); self.constant(d, self.pc.wrapping_add(8) as i32 as i64 as u64); return Some(Next::Fixed(far)) }
            4 | 5 | 20 | 21 => {
                let (s, t) = (self.get(rs), self.get(rt));
                self.rrr(0xEB00_0000, ZR, s, t);
                self.cset(YES, if op & 1 == 0 { EQ } else { NE });
            }
            6 | 22 => zero(self, LE),
            7 | 23 => zero(self, GT),
            17 if rs == 8 && self.fpu => {
                self.put(0xB940_0000 | (offset_of!(Cpu, fcr31) as u32 / 4) << 10 | CPU << 5 | YES);
                self.put(0x5317_5C00 | YES << 5 | YES); // ubfx w24, w24, #23, #1
                if rt & 1 == 0 { self.put(0x5200_0000 | YES << 5 | YES) }
            }
            _ => return None,
        }
        Some(Next::Either(near, self.pc.wrapping_add(8)))
    }

    /// Vérifie que l'adresse est de la mémoire ordinaire ; la laisse, sans ses bits du haut, dans w10.
    fn address(&mut self, rs: u32, imm: i32, size: u32, slot: Option<Next>) {
        let s = self.get(rs);
        self.add_imm(11, s, imm);
        self.put(0x5201_0000 | 11 << 5 | 9); // eor w9, w11, #0x80000000
        self.put(0x7202_0000 | (1 + size.trailing_zeros()) << 10 | 9 << 5 | ZR); // tst w9, #0xC0000000 | size - 1
        self.put(0x1200_7000 | 11 << 5 | 10); // and w10, w11, #0x1fffffff
        self.put(0x7A40_0002 | TOP << 16 | EQ << 12 | 10 << 5);
        self.rrr(0x4B00_0000, 9, 10, GUARD);
        self.put(0x7A40_0000 | WIDE << 16 | LO << 12 | 9 << 5);
        self.bail(LO, slot);
    }
    fn single(&self, r: u32) -> usize { offset_of!(Cpu, f) + if self.fr || r & 1 == 0 { r as usize * 8 } else { (r as usize - 1) * 8 + 4 } }
    fn double(&self, r: u32) -> usize { offset_of!(Cpu, f) + if self.fr { r } else { r & !1 } as usize * 8 }
    fn fload(&mut self, v: u32, r: u32, wide: bool) { let o = if wide { 0xFD40_0000 | self.double(r) as u32 / 8 << 10 } else { 0xBD40_0000 | self.single(r) as u32 / 4 << 10 }; self.put(o | CPU << 5 | v) }
    fn fstore(&mut self, v: u32, r: u32, wide: bool) { let o = if wide { 0xFD00_0000 | self.double(r) as u32 / 8 << 10 } else { 0xBD00_0000 | self.single(r) as u32 / 4 << 10 }; self.put(o | CPU << 5 | v) }

    /// Traduit une instruction sans saut ; faux si elle est pour l'interprète. Compte son temps.
    fn plain(&mut self, i: u32, slot: Option<Next>) -> bool {
        self.held = 0;
        let (rs, rt, rd, sa) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31);
        let imm = i as i16 as i32;
        let long = imm as i64 as u64;
        let mut extra = 0;
        let hi = 0xF900_0000 | (offset_of!(Cpu, hi) as u32 / 8) << 10 | CPU << 5;
        let lo = 0xF900_0000 | (offset_of!(Cpu, lo) as u32 / 8) << 10 | CPU << 5;
        const LOAD: u32 = 1 << 22;
        match i >> 26 {
            0 => match i & 63 {
                0 if i == 0 => {}
                0 => { let (t, d) = (self.get(rt), self.set(rd)); self.put(0x9340_0000 | (64 - sa & 63) << 16 | (31 - sa) << 10 | t << 5 | d) }
                2 => { let (t, d) = (self.get(rt), self.set(rd)); if sa == 0 { self.sxtw(d, t) } else { self.put(0x5300_7C00 | sa << 16 | t << 5 | d) } }
                3 => { let (t, d) = (self.get(rt), self.set(rd)); self.put(0x9340_0000 | sa << 16 | (sa + 31) << 10 | t << 5 | d) }
                4 | 6 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(if i & 63 == 4 { 0x1AC0_2000 } else { 0x1AC0_2400 }, 9, t, s); self.sxtw(d, 9) }
                7 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.put(0x1200_1000 | s << 5 | 9); self.rrr(0x9AC0_2800, 9, t, 9); self.sxtw(d, 9) }
                15 => {}
                16 => { let d = self.set(rd); self.put(hi | LOAD | d) }
                17 => { let s = self.get(rs); self.put(hi | s) }
                18 => { let d = self.set(rd); self.put(lo | LOAD | d) }
                19 => { let s = self.get(rs); self.put(lo | s) }
                20 | 22 | 23 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(match i & 63 { 20 => 0x9AC0_2000, 22 => 0x9AC0_2400, _ => 0x9AC0_2800 }, d, t, s) }
                24 | 25 => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if i & 63 == 24 { 0x9B20_7C00 } else { 0x9BA0_7C00 }, 9, s, t);
                    self.sxtw(10, 9);
                    self.put(lo | 10);
                    self.put(0x9360_FC00 | 9 << 5 | 10); // asr x10, x9, #32
                    self.put(hi | 10);
                    extra = 4;
                }
                26 | 27 => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    let signed = i & 63 == 26;
                    self.rrr(if signed { 0x1AC0_0C00 } else { 0x1AC0_0800 }, 9, s, t);
                    self.put(0x1B00_8000 | t << 16 | s << 10 | 9 << 5 | 10); // msub w10, w9, wt, ws
                    // Diviser par zéro donne 1 ou -1.
                    self.put(0x1280_0000 | 11);
                    if signed {
                        self.rrr(0x6B00_0000, ZR, s, ZR);
                        self.put(0x5A80_0400 | 11 << 16 | GE << 12 | 11 << 5 | 11); // csneg w11, w11, w11, ge
                    }
                    self.rrr(0x6B00_0000, ZR, t, ZR);
                    self.put(0x1A80_0000 | 9 << 16 | EQ << 12 | 11 << 5 | 9);
                    (self.sxtw(9, 9), self.sxtw(10, 10));
                    (self.put(lo | 9), self.put(hi | 10));
                    extra = 36;
                }
                28 | 29 => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(0x9B00_7C00, 9, s, t);
                    self.rrr(if i & 63 == 28 { 0x9B40_7C00 } else { 0x9BC0_7C00 }, 10, s, t);
                    (self.put(lo | 9), self.put(hi | 10));
                    extra = 7;
                }
                32 | 34 => {
                    let (s, t) = (self.get(rs), self.get(rt));
                    self.rrr(if i & 63 == 32 { 0x2B00_0000 } else { 0x6B00_0000 }, 9, s, t);
                    self.bail(VS, slot);
                    let d = self.set(rd);
                    self.sxtw(d, 9);
                }
                33 | 35 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(if i & 63 == 33 { 0x0B00_0000 } else { 0x4B00_0000 }, 9, s, t); self.sxtw(d, 9) }
                36 | 37 | 38 | 45 | 47 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(match i & 63 { 36 => 0x8A00_0000, 37 => 0xAA00_0000, 38 => 0xCA00_0000, 45 => 0x8B00_0000, _ => 0xCB00_0000 }, d, s, t) }
                39 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(0xAA00_0000, 9, s, t); self.rrr(0xAA20_0000, d, ZR, 9) }
                42 | 43 => { let (s, t, d) = (self.get(rs), self.get(rt), self.set(rd)); self.rrr(0xEB00_0000, ZR, s, t); self.cset(d, if i & 63 == 42 { LT } else { LO }) }
                52 | 54 => { let (s, t) = (self.get(rs), self.get(rt)); self.rrr(0xEB00_0000, ZR, s, t); self.bail(if i & 63 == 52 { EQ } else { NE }, slot) }
                56 | 60 => { let n = sa + if i & 63 == 60 { 32 } else { 0 }; let (t, d) = (self.get(rt), self.set(rd)); self.put(0xD340_0000 | (64 - n & 63) << 16 | (63 - n) << 10 | t << 5 | d) }
                58 | 62 => { let n = sa + if i & 63 == 62 { 32 } else { 0 }; let (t, d) = (self.get(rt), self.set(rd)); self.put(0xD340_FC00 | n << 16 | t << 5 | d) }
                59 | 63 => { let n = sa + if i & 63 == 63 { 32 } else { 0 }; let (t, d) = (self.get(rt), self.set(rd)); self.put(0x9340_FC00 | n << 16 | t << 5 | d) }
                _ => return false,
            },
            8 => {
                let s = self.get(rs);
                self.constant(9, long);
                self.rrr(0x2B00_0000, 9, s, 9);
                self.bail(VS, slot);
                let d = self.set(rt);
                self.sxtw(d, 9);
            }
            9 => { let (s, d) = (self.get(rs), self.set(rt)); if s == ZR { self.constant(d, long) } else if imm == 0 { self.sxtw(d, s) } else { self.add_imm(9, s, imm); self.sxtw(d, 9) } }
            10 | 11 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, long); self.rrr(0xEB00_0000, ZR, s, 9); self.cset(d, if i >> 26 == 10 { LT } else { LO }) }
            12..=14 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, i as u16 as u64); self.rrr([0x8A00_0000, 0xAA00_0000, 0xCA00_0000][(i >> 26) as usize - 12], d, s, 9) }
            15 => { let d = self.set(rt); self.constant(d, (i << 16) as i32 as i64 as u64) }
            25 => { let (s, d) = (self.get(rs), self.set(rt)); self.constant(9, long); self.rrr(0x8B00_0000, d, s, 9) }
            // Le cache d'instructions intéresse l'interprète ; pas l'autre.
            47 => if rt & 3 == 0 { return false },
            // Lectures et écritures : l'ordre des octets est celui de l'appareil, mot par mot.
            op @ (32 | 33 | 35 | 36 | 37 | 39 | 55 | 40 | 41 | 43 | 63) => {
                let size = match op { 32 | 36 | 40 => 1, 33 | 37 | 41 => 2, 55 | 63 => 8, _ => 4 };
                self.address(rs, imm, size, slot);
                match size { 1 => self.put(0x5200_0400 | 10 << 5 | 10), 2 => self.put(0x521F_0000 | 10 << 5 | 10), _ => {} }
                let t = if op < 40 || op == 55 { self.set(rt) } else { self.get(rt) };
                let code = match op { 32 => 0x38A0_4800, 33 => 0x78A0_4800, 35 => 0xB8A0_4800, 36 => 0x3860_4800, 37 => 0x7860_4800, 39 => 0xB860_4800, 55 => 0xF860_4800, 40 => 0x3820_4800, 41 => 0x7820_4800, 43 => 0xB820_4800, _ => 0xF820_4800 };
                if op == 63 { self.put(0x93C0_8000 | t << 16 | t << 5 | 9); self.rrr(code, 9, RAM, 10) } else { self.rrr(code, t, RAM, 10) }
                if op == 55 { self.put(0x93C0_8000 | t << 16 | t << 5 | t) }
            }
            op @ (49 | 53 | 57 | 61) if self.fpu => {
                let wide = op & 4 != 0;
                self.address(rs, imm, if wide { 8 } else { 4 }, slot);
                let mem = CPU << 5 | 9 | if wide { 0xF900_0000 | self.double(rt) as u32 / 8 << 10 } else { 0xB900_0000 | self.single(rt) as u32 / 4 << 10 };
                let ror = 0x93C0_8000 | 9 << 16 | 9 << 5 | 9;
                let code = if wide { 0xF820_4800 } else { 0xB820_4800 };
                if op < 56 { self.rrr(code | LOAD, 9, RAM, 10); if wide { self.put(ror) } self.put(mem) } else { self.put(mem | LOAD); if wide { self.put(ror) } self.rrr(code, 9, RAM, 10) }
            }
            17 if self.fpu => { let Some(n) = self.float(i, slot) else { return false }; extra = n }
            _ => return false,
        }
        self.cost += self.pace as u32 + extra;
        true
    }

    /// Calculs à virgule. Rend le temps en plus.
    fn float(&mut self, i: u32, slot: Option<Next>) -> Option<u32> {
        let (kind, ft, fs, fd, op) = (i >> 21 & 31, i >> 16 & 31, i >> 11 & 31, i >> 6 & 31, i & 63);
        let fcr = 0xB900_0000 | (offset_of!(Cpu, fcr31) as u32 / 4) << 10 | CPU << 5;
        const LOAD: u32 = 1 << 22;
        match kind {
            0 => { let d = self.set(ft); let o = self.single(fs) as u32; self.put(0xB980_0000 | o / 4 << 10 | CPU << 5 | d) }
            1 => { let d = self.set(ft); let o = self.double(fs) as u32; self.put(0xF940_0000 | o / 8 << 10 | CPU << 5 | d) }
            2 if fs == 31 => { let d = self.set(ft); self.put(0xB980_0000 | (offset_of!(Cpu, fcr31) as u32 / 4) << 10 | CPU << 5 | d) }
            4 => { let s = self.get(ft); let o = self.single(fs) as u32; self.put(0xB900_0000 | o / 4 << 10 | CPU << 5 | s) }
            5 => { let s = self.get(ft); let o = self.double(fs) as u32; self.put(0xF900_0000 | o / 8 << 10 | CPU << 5 | s) }
            6 if fs == 31 => {
                let s = self.get(ft);
                self.constant(9, 0x0183_FFFF);
                self.rrr(0x0A00_0000, 9, s, 9);
                // Une erreur demandée et autorisée : exception.
                self.put(0x5307_7C00 | 9 << 5 | 10); // lsr w10, w9, #7
                self.put(0x321B_0000 | 10 << 5 | 10); // orr w10, w10, #0x20
                self.put(0x530C_4400 | 9 << 5 | 11); // ubfx w11, w9, #12, #6
                self.rrr(0x6A00_0000, ZR, 10, 11);
                self.bail(NE, slot);
                self.put(fcr | 9);
            }
            16 | 17 => {
                let wide = kind == 17;
                let d = if wide { 0x40_0000 } else { 0 };
                match op {
                    0..=3 => {
                        (self.fload(0, fs, wide), self.fload(1, ft, wide));
                        self.rrr([0x1E20_2800, 0x1E20_3800, 0x1E20_0800, 0x1E20_1800][op as usize] | d, 0, 0, 1);
                        self.fstore(0, fd, wide);
                        return Some(match op { 0 | 1 => 2, 2 => if wide { 7 } else { 4 }, _ => if wide { 57 } else { 28 } });
                    }
                    4 => { self.fload(0, fs, wide); self.put(0x1E21_C000 | d); self.fstore(0, fd, wide); return Some(if wide { 57 } else { 28 }) }
                    5 | 7 => {
                        // Seul le signe change.
                        let (from, to) = if wide { (self.double(fs), self.double(fd)) } else { (self.single(fs), self.single(fd)) };
                        let (mem, k) = if wide { (0xF900_0000, 8) } else { (0xB900_0000, 4) };
                        self.put(mem | LOAD | from as u32 / k << 10 | CPU << 5 | 9);
                        self.put(match (op, wide) { (5, false) => 0x1200_7800, (5, true) => 0x9240_F800, (_, false) => 0x5201_0000, _ => 0xD241_0000 } | 9 << 5 | 9);
                        self.put(mem | to as u32 / k << 10 | CPU << 5 | 9);
                    }
                    6 => { self.fload(0, fs, true); self.fstore(0, fd, true) }
                    12..=15 | 36 => {
                        self.fload(0, fs, wide);
                        if !wide { self.put(0x1E22_C000) }
                        const ROUND: [u32; 4] = [0x1E64_4000, 0x1E65_C000, 0x1E64_C000, 0x1E65_4000];
                        if op < 16 { self.put(ROUND[op as usize - 12] | 1) } else {
                            // Le sens de l'arrondi est choisi par le jeu.
                            for (k, r) in ROUND.into_iter().enumerate() { self.put(r | (k as u32 + 1)) }
                            self.put(fcr | LOAD | 9);
                            self.put(0x1200_0400 | 9 << 5 | 9);
                            for k in 1..4 { self.put(0x7100_001F | k << 10 | 9 << 5); self.put(0x1E60_0C00 | 1 << 16 | EQ << 12 | (k + 1) << 5 | 1) }
                        }
                        // Hors de portée, ou pas un nombre : la plus grande valeur.
                        self.put(0x1E78_0000 | 1 << 5 | 9);
                        self.put(0x1E62_0000 | 9 << 5 | 2);
                        self.rrr(0x1E60_2000, 0, 1, 2);
                        self.put(0x12B0_0000 | 10); // mov w10, #0x7fffffff
                        self.put(0x1A80_0000 | 10 << 16 | EQ << 12 | 9 << 5 | 9);
                        let o = self.single(fd) as u32;
                        self.put(0xB900_0000 | o / 4 << 10 | CPU << 5 | 9);
                    }
                    32 if wide => { self.fload(0, fs, true); self.put(0x1E62_4000); self.fstore(0, fd, false) }
                    33 if !wide => { self.fload(0, fs, false); self.put(0x1E22_C000); self.fstore(0, fd, true) }
                    48.. => {
                        (self.fload(0, fs, wide), self.fload(1, ft, wide));
                        self.rrr(0x1E20_2000 | d, 0, 0, 1);
                        match op & 7 {
                            0 => self.put(0x5280_0000 | 9),
                            1 => self.cset(9, VS),
                            2 => self.cset(9, EQ),
                            3 => { self.cset(9, EQ); self.put(0x1A80_0400 | ZR << 16 | VC << 12 | 9 << 5 | 9) }
                            4 => self.cset(9, MI),
                            5 => self.cset(9, LT),
                            6 => self.cset(9, LS),
                            _ => self.cset(9, LE),
                        }
                        self.put(fcr | LOAD | 10);
                        self.put(0x3309_0000 | 9 << 5 | 10); // bfi w10, w9, #23, #1
                        self.put(fcr | 10);
                    }
                    _ => return None,
                }
            }
            20 if op == 32 || op == 33 => { self.fload_int(fs, false); self.put(if op == 32 { 0x1E22_0000 } else { 0x1E62_0000 } | 9 << 5); self.fstore(0, fd, op == 33) }
            21 if op == 32 || op == 33 => { self.fload_int(fs, true); self.put(if op == 32 { 0x9E22_0000 } else { 0x9E62_0000 } | 9 << 5); self.fstore(0, fd, op == 33) }
            _ => return None,
        }
        Some(0)
    }
    fn fload_int(&mut self, r: u32, wide: bool) {
        let o = if wide { 0xF940_0000 | self.double(r) as u32 / 8 << 10 } else { 0xB940_0000 | self.single(r) as u32 / 4 << 10 };
        self.put(o | CPU << 5 | 9);
    }
}
