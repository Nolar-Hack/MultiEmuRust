//! Coprocesseur de calcul : il transforme les formes à dessiner et mélange le son.
//!
//! Comportement d'après ares (voir THIRD-PARTY.md). Chaque registre vectoriel est un tableau de
//! huit mots de 16 bits : le compilateur en fait des instructions qui travaillent sur les huit.

use crate::ram::Ram;
use crate::rdp::Rdp;
use emu_core::persist;
use std::sync::OnceLock;

type V = [u16; 8];
const NONE: V = [0; 8];

// L'ordre des champs compte : le code traduit y lit par blocs de seize octets.
#[repr(C)]
pub struct Rsp {
    pub r: [u32; 32],
    pub v: [V; 32],
    pub ah: V, pub am: V, pub al: V,
    /// Drapeaux, un par voie : 0 ou 0xFFFF.
    pub co_h: V, pub co_l: V, pub cc_h: V, pub cc_l: V, pub ce: V,
    div_in: u16, div_out: u16, div_double: bool,
    pub pc: u32,
    pub next: u32,
    pub dmem: Box<[u8; 0x1000]>,
    /// Le programme, un mot par instruction.
    pub imem: Box<[u32; 0x400]>,
    /// Pour chaque mot du programme, la case de `MOVES` qui sait le faire.
    pub how: Box<[u8; 0x400]>,
    pub halt: bool,
    pub broke: bool,
    single: bool,
    irq_break: bool,
    pub signals: u8,
    pub semaphore: bool,
    /// Adresses de copie : mémoire interne, mémoire principale, dernière longueur.
    dma: [u32; 3],
    /// L'interruption demandée depuis le dernier relevé.
    pub irq: bool,
    pub lower: bool,
    /// Le programme a changé : le code traduit est à vérifier.
    renewed: bool,
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    jit: Option<Box<crate::jit_rsp::Jit>>,
}
persist!(Rsp { r, v, ah, am, al, co_h, co_l, cc_h, cc_l, ce, div_in, div_out, div_double, pc, next, dmem, imem, halt, broke, single, irq_break, signals, semaphore, dma, irq, lower });

/// Voies reprises par chaque forme de rappel : tout, par deux, par quatre, une seule.
const PICK: [[u8; 8]; 16] = [
    [0, 1, 2, 3, 4, 5, 6, 7], [0, 1, 2, 3, 4, 5, 6, 7], [0, 0, 2, 2, 4, 4, 6, 6], [1, 1, 3, 3, 5, 5, 7, 7],
    [0, 0, 0, 0, 4, 4, 4, 4], [1, 1, 1, 1, 5, 5, 5, 5], [2, 2, 2, 2, 6, 6, 6, 6], [3, 3, 3, 3, 7, 7, 7, 7],
    [0; 8], [1; 8], [2; 8], [3; 8], [4; 8], [5; 8], [6; 8], [7; 8],
];

#[cfg(target_arch = "aarch64")]
const PICK8: [[u8; 16]; 16] = {
    let mut t = [[0; 16]; 16];
    let mut e = 0;
    while e < 16 {
        let mut n = 0;
        while n < 8 { t[e][n * 2] = PICK[e][n] * 2; t[e][n * 2 + 1] = PICK[e][n] * 2 + 1; n += 1 }
        e += 1;
    }
    t
};

#[inline(always)]
fn pick(v: &V, e: usize) -> V {
    #[cfg(target_arch = "aarch64")]
    // SAFETY : tailles égales, et NEON existe sur tous ces processeurs.
    unsafe {
        use std::arch::aarch64::*;
        let t = vqtbl1q_u8(vld1q_u8(v.as_ptr().cast()), vld1q_u8(PICK8[e].as_ptr()));
        std::mem::transmute(t)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let p = &PICK[e];
        std::array::from_fn(|n| v[p[n] as usize & 7])
    }
}

#[inline(always)]
fn each(f: impl Fn(usize) -> u16) -> V {
    let mut o = NONE;
    for n in 0..8 { o[n] = f(n) }
    o
}
#[inline(always)]
fn all(b: bool) -> u16 { if b { 0xFFFF } else { 0 } }
#[inline(always)]
fn sat(v: i32) -> u16 { v.clamp(-32768, 32767) as i16 as u16 }

struct Roots { inverse: [u16; 512], square: [u16; 512] }
fn roots() -> &'static Roots {
    static T: OnceLock<Roots> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Roots { inverse: [0xFFFF; 512], square: [0; 512] };
        for i in 1..512u64 { t.inverse[i as usize] = (((1u64 << 34) / (i + 512) + 1) >> 8) as u16 }
        for i in 0..512u64 {
            let a = (i + 512) >> (i % 2);
            let mut b = 1u64 << 17;
            while a * (b + 1) * (b + 1) < 1 << 44 { b += 1 }
            t.square[i as usize] = (b >> 1) as u16;
        }
        t
    })
}

fn get(v: &V, i: usize) -> u8 { (v[i >> 1 & 7] >> (8 - (i & 1) * 8)) as u8 }
fn put(v: &mut V, i: usize, b: u8) {
    let k = 8 - (i & 1) * 8;
    let w = &mut v[i >> 1 & 7];
    *w = *w & !(0xFF << k) | (b as u16) << k;
}

/// Les seules cases qui peuvent arrêter le coprocesseur : registres de contrôle, et fin de programme.
const CONTROL: u8 = 16;

pub type Move = extern "C" fn(&mut Rsp, u32, &Ram, &mut Rdp);
/// Une fonction par sorte d'instruction : un seul aiguillage au lieu de deux à la suite.
extern "C" fn exact<const A: u32, const B: u32>(me: &mut Rsp, i: u32, ram: &Ram, rdp: &mut Rdp) {
    let (kind, op) = (A >> 2, (A & 3) << 4 | B);
    match kind {
        0 => me.step(i & 0x3FF_FFFF | op << 26, ram, rdp),
        1 => me.step(i & 0x3FF_FFC0 | op, ram, rdp),
        2 => me.vector(i & !63 | op),
        _ => {
            let (s, vt) = (me.r[(i >> 21 & 31) as usize], (i >> 16 & 31) as usize);
            if op < 32 { me.vload(i, s, vt, op as usize) } else { me.vstore(i, s, vt, op as usize & 31) }
        }
    }
}
macro_rules! row { ($a:literal) => { [exact::<$a, 0>, exact::<$a, 1>, exact::<$a, 2>, exact::<$a, 3>, exact::<$a, 4>, exact::<$a, 5>, exact::<$a, 6>, exact::<$a, 7>, exact::<$a, 8>, exact::<$a, 9>, exact::<$a, 10>, exact::<$a, 11>, exact::<$a, 12>, exact::<$a, 13>, exact::<$a, 14>, exact::<$a, 15>] } }
pub static MOVES: [Move; 256] = {
    let rows: [[Move; 16]; 16] = [row!(0), row!(1), row!(2), row!(3), row!(4), row!(5), row!(6), row!(7), row!(8), row!(9), row!(10), row!(11), row!(12), row!(13), row!(14), row!(15)];
    let (mut all, mut k) = ([rows[0][0]; 256], 0);
    while k < 256 { all[k] = rows[k / 16][k % 16]; k += 1 }
    all
};

impl Rsp {
    pub fn new() -> Self {
        Self {
            r: [0; 32], v: [NONE; 32], ah: NONE, am: NONE, al: NONE, co_h: NONE, co_l: NONE, cc_h: NONE, cc_l: NONE, ce: NONE, div_in: 0, div_out: 0, div_double: false,
            pc: 0, next: 4, dmem: Box::new([0; 0x1000]), imem: Box::new([0; 0x400]), how: Box::new([64; 0x400]), halt: true, broke: false, single: false, irq_break: false, signals: 0, semaphore: false,
            dma: [0; 3], irq: false, lower: false, renewed: true,
            #[cfg(all(target_arch = "aarch64", target_os = "android"))]
            jit: crate::jit_rsp::Jit::new(),
        }
    }
    pub fn set_pc(&mut self, pc: u32) { self.pc = pc & 0xFFC; self.next = (self.pc + 4) & 0xFFC }

    // --- Registres vus par le processeur et par le RSP ---

    pub fn read(&mut self, reg: u32) -> u32 {
        match reg & 7 {
            0 => self.dma[0],
            1 => self.dma[1],
            2 | 3 => self.dma[2],
            4 => self.halt as u32 | (self.broke as u32) << 1 | (self.single as u32) << 5 | (self.irq_break as u32) << 6 | (self.signals as u32) << 7,
            7 => std::mem::replace(&mut self.semaphore, true) as u32,
            _ => 0,
        }
    }
    pub fn write(&mut self, reg: u32, v: u32, ram: &Ram, rdp: &mut Rdp) {
        match reg & 7 {
            0 => self.dma[0] = v & 0x1FF8,
            1 => self.dma[1] = v & 0xFF_FFF8,
            2 => self.copy(v, true, ram, rdp),
            3 => self.copy(v, false, ram, rdp),
            4 => {
                let pair = |old: bool, at: u32| match v >> at & 3 { 1 => false, 2 => true, _ => old };
                self.halt = pair(self.halt, 0);
                if v & 4 != 0 { self.broke = false }
                match v >> 3 & 3 { 1 => (self.lower, self.irq) = (true, false), 2 => self.irq = true, _ => {} }
                self.single = pair(self.single, 5);
                self.irq_break = pair(self.irq_break, 7);
                for k in 0..8 { self.signals = self.signals & !(1 << k) | (pair(self.signals >> k & 1 != 0, 9 + k * 2) as u8) << k }
            }
            7 => self.semaphore = false,
            _ => {}
        }
    }
    fn copy(&mut self, v: u32, to_rsp: bool, ram: &Ram, rdp: &mut Rdp) {
        let (len, count, skip) = ((v & 0xFFF | 7) + 1, (v >> 12 & 0xFF) + 1, v >> 20 & 0xFF8);
        let [mut inner, mut outer, _] = self.dma;
        rdp.wait_at(outer, outer + (len + skip) * count);
        let bank = inner & 0x1000;
        for _ in 0..count {
            for _ in 0..len / 4 {
                let at = (inner & 0xFFC) as usize;
                if to_rsp {
                    let v = if outer < 0x80_0000 { ram.r32(outer) } else { 0 };
                    if bank != 0 { self.teach(at / 4, v) } else { self.dmem[at..at + 4].copy_from_slice(&v.to_be_bytes()) }
                } else if outer < 0x80_0000 {
                    ram.w32(outer, if bank != 0 { self.imem[at / 4] } else { u32::from_be_bytes(self.dmem[at..at + 4].try_into().unwrap()) })
                }
                (inner, outer) = (inner + 4, (outer + 4) & 0xFF_FFFF);
            }
            outer = (outer + skip) & 0xFF_FFFF;
        }
        self.dma = [inner & 0xFFF | bank, outer, 0xFF8 | skip << 20];
    }

    // --- Mémoire interne ---

    #[inline(always)]
    fn b(&self, a: u32) -> u8 { self.dmem[a as usize & 0xFFF] }
    #[inline(always)]
    fn sb(&mut self, a: u32, v: u8) { self.dmem[a as usize & 0xFFF] = v }
    #[inline(always)]
    fn h(&self, a: u32) -> u16 { u16::from_be_bytes([self.b(a), self.b(a.wrapping_add(1))]) }
    #[inline(always)]
    fn w(&self, a: u32) -> u32 {
        let a = a as usize & 0xFFF;
        if a <= 0xFFC { u32::from_be_bytes(self.dmem[a..a + 4].try_into().unwrap()) } else { (0..4).fold(0, |v, k| v << 8 | self.dmem[(a + k) & 0xFFF] as u32) }
    }
    #[inline(always)]
    fn sw(&mut self, a: u32, v: u32) {
        let a = a as usize & 0xFFF;
        if a <= 0xFFC { self.dmem[a..a + 4].copy_from_slice(&v.to_be_bytes()) } else { v.to_be_bytes().iter().enumerate().for_each(|(k, b)| self.dmem[(a + k) & 0xFFF] = *b) }
    }

    /// Écrit un mot du programme.
    pub fn teach(&mut self, k: usize, v: u32) {
        self.imem[k] = v;
        self.renewed = true;
        self.how[k] = match v >> 26 {
            0 if v & 63 == 13 => CONTROL as u32 | 1,
            0 => 64 | v & 63,
            17 => 56,
            18 if v >> 25 & 1 != 0 => 128 | v & 63,
            50 => 192 | v >> 11 & 31,
            58 => 224 | v >> 11 & 31,
            op => op,
        } as u8;
    }
    /// À refaire quand le programme revient d'une sauvegarde.
    pub fn relearn(&mut self) { for k in 0..0x400 { self.teach(k, self.imem[k]) } }

    /// Avance d'au plus `most` instructions, et dit combien ont été faites.
    pub fn run(&mut self, most: u32, ram: &Ram, rdp: &mut Rdp) -> u32 {
        let mut n = 0;
        if self.halt { return n }
        #[cfg(all(target_arch = "aarch64", target_os = "android"))]
        if let Some(mut j) = self.jit.take() {
            use crate::jit_rsp::Stop;
            while n < most && !self.halt {
                if std::mem::take(&mut self.renewed) { j.doubt() }
                if self.next == (self.pc + 4) & 0xFFC {
                    match j.go(self, ram, rdp, &mut n, most) { Stop::Seek => continue, Stop::Late => break, Stop::Step => if n >= most { break } }
                }
                self.one(&mut n, ram, rdp);
            }
            self.jit = Some(j);
        }
        while n < most && !self.halt { self.one(&mut n, ram, rdp) }
        n
    }
    #[inline(always)]
    fn one(&mut self, n: &mut u32, ram: &Ram, rdp: &mut Rdp) {
        *n += 1;
        let k = self.pc as usize >> 2 & 0x3FF;
        let (i, how) = (self.imem[k], self.how[k]);
        self.pc = self.next;
        self.next = (self.next + 4) & 0xFFC;
        MOVES[how as usize](self, i, ram, rdp);
        self.r[0] = 0;
        // Lire un registre de contrôle fait attendre plusieurs temps : le programme qui guette
        // en boucle avance donc bien moins vite qu'une instruction par temps.
        if how == CONTROL && i >> 21 & 31 == 0 && !self.halt { *n += 7 }
    }

    #[inline(always)]
    fn branch(&mut self, i: u32, yes: bool) { if yes { self.next = self.pc.wrapping_add((i as i16 as i32 as u32) << 2) & 0xFFC } }

    #[inline(always)]
    fn step(&mut self, i: u32, ram: &Ram, rdp: &mut Rdp) {
        let (rs, rt, rd) = ((i >> 21 & 31) as usize, (i >> 16 & 31) as usize, (i >> 11 & 31) as usize);
        let (s, t) = (self.r[rs], self.r[rt]);
        let imm = i as i16 as i32 as u32;
        let a = s.wrapping_add(imm);
        match i >> 26 {
            0 => {
                let sa = i >> 6 & 31;
                self.r[rd] = match i & 63 {
                    0 => t << sa,
                    2 => t >> sa,
                    3 => (t as i32 >> sa) as u32,
                    4 => t << (s & 31),
                    6 => t >> (s & 31),
                    7 => (t as i32 >> (s & 31)) as u32,
                    8 => { self.next = s & 0xFFC; return }
                    9 => { let back = self.next; self.next = s & 0xFFC; back }
                    32 | 33 => s.wrapping_add(t),
                    34 | 35 => s.wrapping_sub(t),
                    36 => s & t,
                    37 => s | t,
                    38 => s ^ t,
                    39 => !(s | t),
                    42 => ((s as i32) < t as i32) as u32,
                    43 => (s < t) as u32,
                    _ => return,
                }
            }
            1 => {
                let yes = if rt & 1 != 0 { s as i32 >= 0 } else { (s as i32) < 0 };
                if rt & 16 != 0 { self.r[31] = self.next }
                self.branch(i, yes);
            }
            2 => self.next = (i & 0x3FF) << 2,
            3 => { self.r[31] = self.next; self.next = (i & 0x3FF) << 2 }
            4 => self.branch(i, s == t),
            5 => self.branch(i, s != t),
            6 => self.branch(i, s as i32 <= 0),
            7 => self.branch(i, s as i32 > 0),
            8 | 9 => self.r[rt] = a,
            10 => self.r[rt] = ((s as i32) < imm as i32) as u32,
            11 => self.r[rt] = (s < imm) as u32,
            12 => self.r[rt] = s & i & 0xFFFF,
            13 => self.r[rt] = s | i & 0xFFFF,
            14 => self.r[rt] = s ^ i & 0xFFFF,
            15 => self.r[rt] = i << 16,
            16 => match rs {
                0 => self.r[rt] = if rd & 8 != 0 { rdp.read(rd as u32) } else { self.read(rd as u32) },
                4 => if rd & 8 != 0 { rdp.write(rd as u32, t, ram, &self.dmem) } else { self.write(rd as u32, t, ram, rdp) },
                _ => {}
            },
            17 => {
                (self.halt, self.broke) = (true, true);
                if self.irq_break { self.irq = true }
            }
            18 => if rs & 16 != 0 { self.vector(i) } else { self.moves(i, rs, rt, rd) },
            32 => self.r[rt] = self.b(a) as i8 as i32 as u32,
            33 => self.r[rt] = self.h(a) as i16 as i32 as u32,
            35 | 39 => self.r[rt] = self.w(a),
            36 => self.r[rt] = self.b(a) as u32,
            37 => self.r[rt] = self.h(a) as u32,
            40 => self.sb(a, t as u8),
            41 => { let [x, y] = (t as u16).to_be_bytes(); self.sb(a, x); self.sb(a.wrapping_add(1), y) }
            43 => self.sw(a, t),
            50 => self.vload(i, s, rt, rd),
            58 => self.vstore(i, s, rt, rd),
            _ => {}
        }
    }

    // --- Échanges avec les vecteurs ---

    fn moves(&mut self, i: u32, rs: usize, rt: usize, rd: usize) {
        let e = (i >> 7 & 15) as usize;
        match rs {
            0 => self.r[rt] = (((get(&self.v[rd], e) as u16) << 8) | get(&self.v[rd], (e + 1) & 15) as u16) as i16 as i32 as u32,
            4 => {
                put(&mut self.v[rd], e, (self.r[rt] >> 8) as u8);
                if e != 15 { put(&mut self.v[rd], e + 1, self.r[rt] as u8) }
            }
            2 => {
                let bits = |v: &V| (0..8).fold(0u32, |b, n| b | (v[n] as u32 & 1) << n);
                let v = match rd & 3 { 0 => bits(&self.co_h) << 8 | bits(&self.co_l), 1 => bits(&self.cc_h) << 8 | bits(&self.cc_l), _ => bits(&self.ce) };
                self.r[rt] = v as u16 as i16 as i32 as u32;
            }
            6 => {
                let t = self.r[rt];
                let mask = |b: u32| each(|n| all(b >> n & 1 != 0));
                match rd & 3 { 0 => (self.co_h, self.co_l) = (mask(t >> 8), mask(t)), 1 => (self.cc_h, self.cc_l) = (mask(t >> 8), mask(t)), _ => self.ce = mask(t) }
            }
            _ => {}
        }
    }

    #[inline(always)]
    fn vload(&mut self, i: u32, s: u32, vt: usize, op: usize) {
        let e = (i >> 7 & 15) as usize;
        let imm = ((i as i32) << 25 >> 25) as u32;
        let at = |k: u32| s.wrapping_add(imm << k);
        // Quelques octets à la suite, sans dépasser la fin du registre.
        let run = |me: &mut Self, a: u32, n: usize| for k in e..(e + n).min(16) { let b = me.b(a.wrapping_add((k - e) as u32)); put(&mut me.v[vt], k, b) };
        match op {
            0 => run(self, at(0), 1),
            1 => run(self, at(1), 2),
            2 => run(self, at(2), 4),
            3 => {
                let a = at(3);
                if e == 0 && a & 0xFFF <= 0xFF8 {
                    let (x, y) = (self.w(a), self.w(a.wrapping_add(4)));
                    self.v[vt][..4].copy_from_slice(&[(x >> 16) as u16, x as u16, (y >> 16) as u16, y as u16]);
                } else { run(self, a, 8) }
            }
            4 => {
                let a = at(4);
                if e == 0 && a & 15 == 0 {
                    let m: &[u8; 16] = self.dmem[a as usize & 0xFF0..][..16].try_into().unwrap();
                    let mut v = NONE;
                    for n in 0..8 { v[n] = u16::from_be_bytes([m[n * 2], m[n * 2 + 1]]) }
                    self.v[vt] = v;
                } else { run(self, a, 16 - (a & 15) as usize) }
            }
            5 => {
                let a = at(4);
                let from = (16 + e).wrapping_sub(a as usize & 15);
                for (n, k) in (from..16).enumerate() { let b = self.b((a & !15) + n as u32); put(&mut self.v[vt], k, b) }
            }
            6..=8 => {
                let (k, wide) = if op == 8 { (4, 2) } else { (3, 1) };
                let a = at(k);
                let index = (a & 7).wrapping_sub(e as u32);
                let mut v = NONE;
                for n in 0..8 { v[n] = (self.b((a & !7) + (index.wrapping_add(n as u32 * wide) & 15)) as u16) << if op == 6 { 8 } else { 7 } }
                self.v[vt] = v;
            }
            9 => {
                let a = at(4);
                let index = (a & 7).wrapping_sub(e as u32);
                let mut t = NONE;
                for n in 0..4 {
                    t[n] = (self.b((a & !7) + (index.wrapping_add(n as u32 * 4) & 15)) as u16) << 7;
                    t[n + 4] = (self.b((a & !7) + (index.wrapping_add(n as u32 * 4 + 8) & 15)) as u16) << 7;
                }
                for k in e..(e + 8).min(16) { put(&mut self.v[vt], k, get(&t, k)) }
            }
            10 => {
                let mut a = at(4);
                for k in 16 - e..e + 16 { let b = self.b(a); put(&mut self.v[vt], k & 15, b); a = a.wrapping_add(4) }
            }
            11 => {
                let a = at(4);
                let start = a & !7;
                let mut a = (e as u32 + (a & 8)) & 15;
                for n in 0..8 {
                    let r = (vt & !7) + ((e >> 1) + n & 7);
                    for k in 0..2 { let b = self.b(start + a); put(&mut self.v[r], n * 2 + k, b); a = (a + 1) & 15 }
                }
            }
            _ => {}
        }
    }

    #[inline(always)]
    fn vstore(&mut self, i: u32, s: u32, vt: usize, op: usize) {
        let e = (i >> 7 & 15) as usize;
        let imm = ((i as i32) << 25 >> 25) as u32;
        let at = |k: u32| s.wrapping_add(imm << k);
        let v = self.v[vt];
        let mut run = |a: u32, from: usize, n: usize| for k in 0..n { self.sb(a.wrapping_add(k as u32), get(&v, (from + k) & 15)) };
        match op {
            0 => run(at(0), e, 1),
            1 => run(at(1), e, 2),
            2 => run(at(2), e, 4),
            3 => {
                let a = at(3);
                if e == 0 { self.sw(a, (v[0] as u32) << 16 | v[1] as u32); self.sw(a.wrapping_add(4), (v[2] as u32) << 16 | v[3] as u32) } else { run(a, e, 8) }
            }
            4 => {
                let a = at(4);
                if e == 0 && a & 15 == 0 {
                    let m: &mut [u8; 16] = (&mut self.dmem[a as usize & 0xFF0..][..16]).try_into().unwrap();
                    for n in 0..8 { [m[n * 2], m[n * 2 + 1]] = v[n].to_be_bytes() }
                } else { run(a, e, 16 - (a & 15) as usize) }
            }
            5 => { let a = at(4); let n = a as usize & 15; run(a & !15, e + 16 - n, n) }
            6 | 7 => {
                let a = at(3);
                for n in 0..8 {
                    let k = e + n;
                    let high = (k & 15 < 8) == (op == 6);
                    let b = if high { (v[k & 7] >> 8) as u8 } else { (v[k & 7] >> 7) as u8 };
                    self.sb(a.wrapping_add(n as u32), b);
                }
            }
            8 => {
                let a = at(4);
                for n in 0..8 {
                    let b = get(&v, (e + n * 2) & 15) << 1 | get(&v, (e + n * 2 + 1) & 15) >> 7;
                    self.sb((a & !7) + ((a & 7) + n as u32 * 2 & 15), b);
                }
            }
            9 => {
                let a = at(4);
                let from: Option<[usize; 4]> = match e {
                    0 | 15 => Some([0, 1, 2, 3]), 1 => Some([6, 7, 4, 5]), 4 => Some([1, 2, 3, 0]), 5 => Some([7, 4, 5, 6]),
                    8 => Some([4, 5, 6, 7]), 11 => Some([3, 0, 1, 2]), 12 => Some([5, 6, 7, 4]), _ => None,
                };
                for n in 0..4 { self.sb((a & !7) + ((a & 7) + n as u32 * 4 & 15), from.map_or(0, |f| (v[f[n]] >> 7) as u8)) }
            }
            10 => { let a = at(4); for n in 0..16 { self.sb((a & !7) + ((a & 7) + n as u32 & 15), get(&v, (e + n) & 15)) } }
            11 => {
                let a = at(4);
                let (start, mut base, mut k) = (a & !7, (a & 7).wrapping_sub(e as u32 & !1), 16 - (e & !1));
                for r in vt & !7..(vt & !7) + 8 {
                    for _ in 0..2 {
                        let b = get(&self.v[r], k & 15);
                        self.sb(start + (base & 15), b);
                        (base, k) = (base.wrapping_add(1), k + 1);
                    }
                }
            }
            _ => {}
        }
    }

    // --- Calculs sur huit voies ---

    #[inline(always)]
    fn acc(&self, n: usize) -> i64 { (self.ah[n] as i16 as i64) << 32 | (self.am[n] as i64) << 16 | self.al[n] as i64 }
    #[inline(always)]
    fn acc_set(&mut self, n: usize, v: i64) { (self.ah[n], self.am[n], self.al[n]) = ((v >> 32) as u16, (v >> 16) as u16, v as u16) }
    /// Ajoute, à chaque voie, un produit de 32 bits signé.
    #[inline(always)]
    fn add(&mut self, p: [i32; 8]) {
        for n in 0..8 {
            let low = (self.am[n] as u32) << 16 | self.al[n] as u32;
            let (sum, carry) = low.overflowing_add(p[n] as u32);
            self.ah[n] = self.ah[n].wrapping_add((p[n] >> 31) as u16).wrapping_add(carry as u16);
            (self.am[n], self.al[n]) = ((sum >> 16) as u16, sum as u16);
        }
    }
    #[inline(always)]
    fn load(&mut self, p: [i32; 8]) {
        for n in 0..8 { (self.ah[n], self.am[n], self.al[n]) = ((p[n] >> 31) as u16, (p[n] >> 16) as u16, p[n] as u16) }
    }
    /// Le milieu du total, ramené dans ses bornes ; ou sa partie basse.
    #[inline(always)]
    fn high(&self) -> V { each(|n| sat((self.ah[n] as i16 as i32) << 16 | self.am[n] as i32)) }
    #[inline(always)]
    fn low(&self) -> V {
        each(|n| {
            let v = (self.ah[n] as i16 as i32) << 16 | self.am[n] as i32;
            if v < -32768 { 0 } else if v > 32767 { 0xFFFF } else { self.al[n] }
        })
    }
    #[inline(always)]
    fn clear_flags(&mut self) { (self.co_h, self.co_l) = (NONE, NONE) }

    #[inline(always)]
    fn vector(&mut self, i: u32) {
        let e = (i >> 21 & 15) as usize;
        let (vt, vs, vd) = ((i >> 16 & 31) as usize, (i >> 11 & 31) as usize, (i >> 6 & 31) as usize);
        let op = i & 63;
        let s = self.v[vs];
        let t = pick(&self.v[vt], e);
        let mut ss = [0i32; 8];
        let mut ts = [0i32; 8];
        for n in 0..8 { ss[n] = s[n] as i16 as i32; ts[n] = t[n] as i16 as i32 }
        macro_rules! map { (|$n:ident| $x:expr) => {{ let mut o = [0i32; 8]; for $n in 0..8 { o[$n] = $x } o }} }
        let out = match op {
            // Produits qui remplacent le total.
            0 | 1 => {
                // Deux fois le produit, arrondi : (2p + 0x8000) >> 16 tient sur 17 bits.
                let p = map!(|n| ss[n] * ts[n]);
                let h = map!(|n| (p[n] + 0x4000) >> 15);
                for n in 0..8 { (self.ah[n], self.am[n], self.al[n]) = ((h[n] >> 16) as u16, h[n] as u16, ((p[n] as u16) << 1).wrapping_add(0x8000)) }
                if op == 0 { each(|n| sat(h[n])) } else { each(|n| if (self.ah[n] as i16) < 0 { 0 } else if (self.ah[n] ^ self.am[n]) as i16 >= 0 { self.am[n] } else { 0xFFFF }) }
            }
            2 | 10 => {
                for n in 0..8 {
                    let p = if vs & 1 != 0 { (ts[n] as i64) << 16 } else { ts[n] as i64 };
                    let a = self.acc(n);
                    if (op == 2) == (a >= 0) { self.acc_set(n, (a + p) << 16 >> 16) }
                }
                self.high()
            }
            3 => {
                for n in 0..8 {
                    let mut p = ss[n] * ts[n];
                    if p < 0 { p += 31 }
                    (self.ah[n], self.am[n], self.al[n]) = ((p >> 16) as u16, p as u16, 0);
                }
                each(|n| sat(((self.ah[n] as i32) << 16 | self.am[n] as i32) >> 1) & !15)
            }
            4 => { (self.ah, self.am) = (NONE, NONE); self.al = each(|n| (s[n] as u32 * t[n] as u32 >> 16) as u16); self.al }
            5 => { self.load(map!(|n| ss[n] * t[n] as i32)); self.am }
            6 => { self.load(map!(|n| s[n] as i32 * ts[n])); self.al }
            7 => {
                let p = map!(|n| ss[n] * ts[n]);
                for n in 0..8 { (self.ah[n], self.am[n], self.al[n]) = ((p[n] >> 16) as u16, p[n] as u16, 0) }
                each(|n| sat(p[n]))
            }
            // Produits qui s'y ajoutent.
            8 | 9 => {
                let p = map!(|n| ss[n] * ts[n]);
                self.add(p);
                self.add(p);
                if op == 8 { self.high() } else { each(|n| if (self.ah[n] as i16) < 0 { 0 } else if self.ah[n] != 0 || (self.am[n] as i16) < 0 { 0xFFFF } else { self.am[n] }) }
            }
            11 => {
                for n in 0..8 {
                    let mut p = (self.ah[n] as i32) << 16 | self.am[n] as i32;
                    if p < 0 && p & 32 == 0 { p += 32 } else if p >= 32 && p & 32 == 0 { p -= 32 }
                    (self.ah[n], self.am[n]) = ((p >> 16) as u16, p as u16);
                }
                each(|n| sat(((self.ah[n] as i32) << 16 | self.am[n] as i32) >> 1) & !15)
            }
            12 => { self.add(map!(|n| (s[n] as u32 * t[n] as u32 >> 16) as i32)); self.low() }
            13 => { self.add(map!(|n| ss[n] * t[n] as i32)); self.high() }
            14 => { self.add(map!(|n| s[n] as i32 * ts[n])); self.low() }
            15 => {
                let p = map!(|n| (((self.ah[n] as i32) << 16) | self.am[n] as i32).wrapping_add(ss[n] * ts[n]));
                for n in 0..8 { (self.ah[n], self.am[n]) = ((p[n] >> 16) as u16, p[n] as u16) }
                each(|n| sat(p[n]))
            }
            16 => {
                let p = map!(|n| ss[n] + ts[n] + (self.co_l[n] & 1) as i32);
                self.al = each(|n| p[n] as u16);
                self.clear_flags();
                each(|n| sat(p[n]))
            }
            17 => {
                let p = map!(|n| ss[n] - ts[n] - (self.co_l[n] & 1) as i32);
                self.al = each(|n| p[n] as u16);
                self.clear_flags();
                each(|n| sat(p[n]))
            }
            19 => {
                self.al = each(|n| if ss[n] < 0 { t[n].wrapping_neg() } else if ss[n] > 0 { t[n] } else { 0 });
                each(|n| if ss[n] < 0 && ts[n] == -32768 { 32767 } else { self.al[n] })
            }
            20 => {
                self.al = each(|n| s[n].wrapping_add(t[n]));
                (self.co_l, self.co_h) = (each(|n| all(self.al[n] < s[n])), NONE);
                self.al
            }
            21 => {
                self.al = each(|n| s[n].wrapping_sub(t[n]));
                (self.co_l, self.co_h) = (each(|n| all(s[n] < t[n])), each(|n| all(s[n] != t[n])));
                self.al
            }
            29 => match e { 8 => self.ah, 9 => self.am, 10 => self.al, _ => NONE },
            32..=35 => {
                let (h, l) = (self.co_h, self.co_l);
                self.cc_l = match op {
                    32 => each(|n| all(ss[n] < ts[n]) | all(ss[n] == ts[n]) & h[n] & l[n]),
                    33 => each(|n| all(s[n] == t[n]) & !h[n]),
                    34 => each(|n| all(s[n] != t[n]) | h[n]),
                    _ => each(|n| all(ss[n] > ts[n]) | all(ss[n] == ts[n]) & !(h[n] & l[n])),
                };
                self.al = each(|n| self.cc_l[n] & s[n] | !self.cc_l[n] & t[n]);
                self.cc_h = NONE;
                self.clear_flags();
                self.al
            }
            36 => {
                for n in 0..8 {
                    let (cl, ch) = (self.co_l[n], self.co_h[n]);
                    let sum = s[n].wrapping_add(t[n]);
                    let (zero, whole) = (all(sum == 0), all(sum >= s[n]));
                    let low = zero & whole | self.ce[n] & (zero | whole);
                    let (a, b) = (cl & !ch, !cl & !ch);
                    self.cc_l[n] = a & low | !a & self.cc_l[n];
                    self.cc_h[n] = b & all(s[n] >= t[n]) | !b & self.cc_h[n];
                    let take = cl & self.cc_l[n] | !cl & self.cc_h[n];
                    self.al[n] = take & (t[n] ^ cl).wrapping_sub(cl) | !take & s[n];
                }
                self.clear_flags();
                self.ce = NONE;
                self.al
            }
            37 => {
                for n in 0..8 {
                    // Signes contraires : on compare à l'opposé.
                    let apart = ((s[n] ^ t[n]) as i16 >> 15) as u16;
                    let neg = (t[n] as i16 >> 15) as u16;
                    let r = s[n].wrapping_add((t[n] ^ !apart).wrapping_sub(!apart));
                    let (le, ge) = (all(r as i16 <= 0), all(r as i16 >= 0));
                    self.cc_l[n] = apart & le | !apart & neg;
                    self.cc_h[n] = apart & neg | !apart & ge;
                    let take = apart & le | !apart & ge;
                    self.al[n] = take & (t[n] ^ apart).wrapping_sub(apart) | !take & s[n];
                    self.co_l[n] = apart;
                    self.co_h[n] = all(r != 0) & all(s[n] != !t[n]);
                    self.ce[n] = apart & all(r == 0xFFFF);
                }
                self.al
            }
            38 => {
                for n in 0..8 {
                    let apart = ((s[n] ^ t[n]) as i16 >> 15) as u16;
                    let neg = (t[n] as i16 >> 15) as u16;
                    let r = s[n].wrapping_add((t[n] ^ !apart).wrapping_sub(!apart));
                    let (lt, ge) = (all((r as i16) < 0), all(r as i16 >= 0));
                    self.cc_l[n] = apart & lt | !apart & neg;
                    self.cc_h[n] = apart & neg | !apart & ge;
                    let take = apart & lt | !apart & ge;
                    self.al[n] = take & (t[n] ^ apart) | !take & s[n];
                }
                self.clear_flags();
                self.ce = NONE;
                self.al
            }
            39 => { self.al = each(|n| self.cc_l[n] & s[n] | !self.cc_l[n] & t[n]); self.clear_flags(); self.al }
            40 => { self.al = each(|n| s[n] & t[n]); self.al }
            41 => { self.al = each(|n| !(s[n] & t[n])); self.al }
            42 => { self.al = each(|n| s[n] | t[n]); self.al }
            43 => { self.al = each(|n| !(s[n] | t[n])); self.al }
            44 => { self.al = each(|n| s[n] ^ t[n]); self.al }
            45 => { self.al = each(|n| !(s[n] ^ t[n])); self.al }
            // Inverses et racines, une voie à la fois.
            48..=54 => {
                let x = self.v[vt][e & 7];
                let one = match op {
                    51 => t[vs & 7],
                    50 | 54 => { (self.div_double, self.div_in) = (true, x); self.div_out }
                    _ => {
                        let long = op & 1 != 0 && self.div_double;
                        let v = if long { (self.div_in as u32) << 16 | x as u32 } else { x as i16 as i32 as u32 } as i32;
                        let r = Self::divide(v, op >= 52);
                        self.div_double = false;
                        self.div_out = (r >> 16) as u16;
                        r as u16
                    }
                };
                self.al = t;
                self.v[vd][vs & 7] = one;
                return;
            }
            55 | 63 => return,
            _ => { self.al = each(|n| s[n].wrapping_add(t[n])); NONE }
        };
        self.v[vd] = out;
    }

    fn divide(v: i32, root: bool) -> u32 {
        let mask = v >> 31;
        let mut d = (v ^ mask) as u32;
        if v > -32768 { d = d.wrapping_sub(mask as u32) }
        if d == 0 { return 0x7FFF_FFFF }
        if v == -32768 { return 0xFFFF_0000 }
        let shift = d.leading_zeros();
        let k = (((d as u64) << shift & 0x7FC0_0000) >> 22) as usize;
        let t = roots();
        let r = if root { t.square[k & 0x1FE | shift as usize & 1] } else { t.inverse[k] } as u32;
        let r = (0x10000 | r) << 14;
        (r >> if root { (31 - shift) >> 1 } else { 31 - shift }) ^ mask as u32
    }
}
