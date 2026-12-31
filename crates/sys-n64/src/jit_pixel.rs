//! Écrit, pour chaque réglage de dessin, le code ARM 64 bits qui peint une ligne, huit pixels à la fois.
//!
//! Le résultat est, au bit près, celui de `pixel::span` ; ce qui est rare lui est laissé.

use crate::pixel::*;
use emu_core::zone::{Quick, Zone};
use std::cell::Cell;
use std::collections::HashMap;
use std::mem::offset_of;
use std::sync::atomic::{AtomicU32, Ordering::*};

const SIZE: usize = 8 << 20;

/// Tout ce qui change le code, sans les valeurs des couleurs.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    fine: bool, textured: bool, exact: bool, seen: bool,
    cycles: u8, copy: bool, mix: [Mix; 2], blender: [[u8; 4]; 2], force: bool,
    alpha_test: u8, alpha_cvg: bool, cvg_alpha: bool,
    z_cmp: bool, z_set: bool, z_mode: u8, z_prim: bool,
    memory: bool, persp: bool, filter: u8,
    tex: [Option<Map>; 2],
    lod: Option<Lod>,
}
/// Une tranche de distances où les mêmes versions de la texture servent.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Lod {
    /// Vu de près ; sinon le rang de la version, ou la dernière.
    pub near: bool, pub level: u8, pub last: bool,
    pub sharpen: bool, pub detail: bool,
}
impl Lod {
    /// La tranche de rang `k` : de près, puis chaque version, puis la dernière.
    pub fn of(st: &Style, k: usize) -> Self {
        let top = st.levels;
        Self { near: k == 0, level: if k == 0 { 0 } else { (k - 1).min(top) as u8 }, last: k == 0 && top == 0 || k > top, sharpen: st.sharpen, detail: st.detail }
    }
    /// Les deux versions mêlées.
    pub fn tiles(&self, top: usize) -> [usize; 2] {
        let lv = (self.level as usize).min(top);
        if self.detail { if self.near { [0, 1] } else { [(lv + 1).min(top + 1), (lv + 2).min(top + 1)] } } else { [lv, if self.near && !self.sharpen { lv } else { (lv + 1).min(top) }] }
    }
    fn span(&self) -> [u32; 2] { if self.near { [0, 32] } else if self.last { [32 << self.level, 0x8000] } else { [32 << self.level, 64 << self.level] } }
}
/// Façon dont une texture se répète, sur chaque axe.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Map { shift: [u8; 2], low: [bool; 2], clamp: [bool; 2], mask: [u8; 2], mirror: [bool; 2] }

/// Huit fois la même valeur, ou huit valeurs.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Q([i16; 8]);
fn h(v: i32) -> Q { Q([v as i16; 8]) }
fn w(v: [i32; 4]) -> Q { Q(std::array::from_fn(|i| (v[i / 2] >> (i % 2 * 16)) as i16)) }

// Cases de la banque de constantes.
const LANES: u32 = 0;
const FOUR0: u32 = 1;
const FOUR1: u32 = 2;
const PICK0: u32 = 3;
const PICK1: u32 = 4;
const WRAP: u32 = 5;
const FAR: u32 = 6;
const LEAST: u32 = 7;
const BLEND: u32 = 8;
const FOG: u32 = 12;
const Z_PRIM: u32 = 16;
const UMIN: u32 = 17;
const UMAX: u32 = 18;
const MIN_LEVEL: u32 = 19;
const TEX: u32 = 20;
const PER: u32 = 9;
const FIXED: u32 = TEX + PER * 2 - PRIM as u32;
const SLOTS: usize = FIXED as usize + REGS;
pub type Bank = [Q; SLOTS];

/// Les valeurs qu'utilise le code d'un réglage.
pub fn bank(st: &Style, tex: [Option<&Tex>; 2]) -> Bank {
    let mut b = [h(0); SLOTS];
    let pick = |c: usize| -> Q { let b: [u8; 16] = std::array::from_fn(|i| ((i % 8) * 4 + c + i / 8) as u8); Q(std::array::from_fn(|i| i16::from_le_bytes([b[i * 2], b[i * 2 + 1]]))) };
    b[LANES as usize] = Q([0, 1, 2, 3, 4, 5, 6, 7]);
    (b[FOUR0 as usize], b[FOUR1 as usize]) = (w([0, 1, 2, 3]), w([4, 5, 6, 7]));
    (b[PICK0 as usize], b[PICK1 as usize]) = (pick(0), pick(2));
    b[WRAP as usize] = h(0x1FF);
    b[FAR as usize] = w([0x3FFFF; 4]);
    b[LEAST as usize] = h(if st.copy { 128 } else { st.blend[3] });
    for k in 0..4 { b[BLEND as usize + k] = h(st.blend[k]); b[FOG as usize + k] = h(st.fog[k]) }
    if let Some((z, _)) = st.z_prim { b[Z_PRIM as usize] = w([z; 4]) }
    (b[UMIN as usize], b[UMAX as usize]) = (w([-65536; 4]), w([65535; 4]));
    b[MIN_LEVEL as usize] = w([st.min_level; 4]);
    for (j, t) in tex.into_iter().enumerate() {
        let Some(t) = t else { continue };
        let at = (TEX + PER * j as u32) as usize;
        for k in 0..2 {
            b[at + k * 4] = if t.shift[k] < 11 { w([t.low[k]; 4]) } else { h(t.low[k]) };
            (b[at + k * 4 + 1], b[at + k * 4 + 2]) = (h(t.last[k] << 5), h(t.last[k]));
            b[at + k * 4 + 3] = h((1 << t.mask[k]) - 1);
        }
        b[at + 8] = h(t.width);
    }
    for k in PRIM as usize..REGS { b[FIXED as usize + k] = h(st.fixed[k]) }
    b
}

/// Ce que reçoit le code d'une ligne.
#[repr(C, align(16))]
pub struct Row {
    /// Valeur au bord gauche et pente : quatre couleurs, s, t, w, profondeur.
    pub start: [[f32; 4]; 8],
    /// Petites réserves du code.
    pub room: [[u32; 4]; 4],
    /// s, t, w un pixel plus à droite, puis une ligne plus bas.
    pub near: [[f32; 4]; 6],
    pub dz: [i32; 4],
    /// Un pixel d'origine en pixels fins, pour les rectangles sans agrandissement.
    pub step: [f32; 4],
    pub bank: *const Q,
    /// Couleurs et profondeurs du premier pixel, dans la copie fine ou en mémoire ; et ce qu'on en a vu.
    pub color: *mut u8, pub depth: *mut u8, pub seen: [*mut u8; 2],
    pub tex: [*const u32; 2],
    /// Pixels : du premier au dernier exclu ; aucun groupe ne va au-delà de `limit`. `x` avance.
    pub x: i64, pub from: i64, pub to: i64, pub limit: i64,
}

/// Combien de codes ont été écrits : un fil qui en voit de nouveaux doit d'abord oublier ce qu'il avait lu d'avance.
static WRITTEN: AtomicU32 = AtomicU32::new(0);
pub fn fresh() {
    thread_local! { static SEEN: Cell<u32> = const { Cell::new(0) } }
    let now = WRITTEN.load(Acquire);
    // SAFETY : ne fait que vider les instructions déjà lues.
    SEEN.with(|s| if s.replace(now) != now { unsafe { std::arch::asm!("isb") } });
}

pub type Code = unsafe extern "C" fn(*mut Row);

pub struct Pens { zone: Zone, used: usize, known: HashMap<Key, Option<Code>, Quick> }

/// L'image dépasse-t-elle de la mémoire ?
fn beyond(t: &Target) -> bool { t.addr + t.pitch * t.rows * t.bytes + 64 > crate::ram::RAM as u32 }
/// La texture se lit-elle sans précaution ?
fn easy(t: &Tex) -> bool {
    let most = |k: usize| { let all = (1i64 << t.mask[k]) - 1; if t.mask[k] == 0 { t.last[k] as i64 } else if t.clamp[k] { all.min(t.last[k] as i64) } else { all } };
    let end = most(1) * t.width as i64 + most(0);
    t.from == 0 && t.wrap == -1 && t.odd == 0 && !t.yuv && end < 0x1_0000 && end < t.data.len() as i64 && most(0) < t.width as i64
}

impl Pens {
    pub fn new() -> Option<Self> { Some(Self { zone: Zone::new(SIZE)?, used: 0, known: HashMap::default() }) }
    pub fn full(&self) -> bool { (self.used + 0x4000) * 4 > SIZE }
    /// Personne ne doit être en train de peindre.
    pub fn clear(&mut self) { self.used = 0; self.known.clear() }

    /// Le code pour ce réglage, s'il s'y prête : dans l'image d'origine, ou dans la copie fine.
    pub fn find(&mut self, st: &Style, textured: bool, exact: bool, fine: bool, lod: Option<Lod>) -> Option<Code> {
        let [a, b] = lod.map_or([0, 1], |l| l.tiles(st.levels));
        let both = [(st.uses.tex0, (st.tile + a) & 7), (st.uses.tex1, (st.tile + b) & 7)].map(|(yes, k)| if yes && textured { st.tex.get(k).and_then(|t| t.as_ref()) } else { None });
        let odd = |v: u8| v == NOISE;
        let bytes = st.color.bytes;
        if st.uses.noise || textured && st.lod != lod.is_some() || st.alpha_test == 2 || st.filter == 2 || both.iter().flatten().any(|t| !easy(t)) || st.mix[2 - st.cycles as usize..].as_flattened().as_flattened().iter().any(|v| odd(*v)) { return None }
        if !fine && (bytes != 2 || st.color.addr & 3 != 0 || st.color.pitch & 1 != 0 || beyond(&st.color) || st.depth.as_ref().is_some_and(|z| beyond(z)) || st.depth.as_ref().is_some_and(|z| z.addr & 3 != 0)) { return None }
        let map = |t: &Tex| Map {
            shift: t.shift.map(|v| v as u8), low: t.low.map(|v| v != 0), clamp: t.clamp, mirror: t.mirror,
            // Une coordonnée qui ne peut pas dépasser n'a pas à être repliée.
            mask: std::array::from_fn(|k| if t.clamp[k] && t.last[k] < 1 << t.mask[k] { 0 } else { t.mask[k] as u8 }),
        };
        let key = Key {
            fine, textured, exact: exact && fine, seen: st.color.scale > 0, cycles: st.cycles, copy: st.copy, mix: if st.copy { Default::default() } else { st.mix }, blender: st.blender, force: st.force,
            alpha_test: st.alpha_test, alpha_cvg: st.alpha_cvg, cvg_alpha: st.cvg_alpha, z_cmp: st.z_cmp, z_set: st.z_set, z_mode: st.z_mode, z_prim: st.z_prim.is_some(),
            memory: st.uses.memory, persp: st.persp, filter: if st.copy { 0 } else { st.filter }, tex: both.map(|t| t.map(map)), lod,
        };
        if let Some(c) = self.known.get(&key) { return *c }
        let mut p = Pen { a: vec![], free: 0xFFFF_FF00, key: key.clone(), out: vec![], stop: vec![], lost: false };
        p.write();
        let c = if self.full() || p.lost { None } else {
            self.zone.write(self.used, &p.a);
            // SAFETY : l'adresse d'un code que l'on vient d'écrire.
            let c = unsafe { std::mem::transmute::<*mut u32, Code>(self.zone.code.add(self.used)) };
            self.used += p.a.len();
            WRITTEN.fetch_add(1, Release);
            Some(c)
        };
        self.known.insert(key, c);
        c
    }
}

// Registres ordinaires.
const ROW: u32 = 0;
const BANK: u32 = 1;
const X: u32 = 2;
const COLOR: u32 = 3;
const DEPTH: u32 = 4;
const SEEN: u32 = 5;
const ZSEEN: u32 = 6;
const TEXEL: u32 = 7; // et 8

/// Une couleur en cours : son registre, ses bornes, et si le registre peut resservir.
#[derive(Clone, Copy)]
struct Val { r: u32, lo: i32, hi: i32, own: bool }

struct Pen { a: Vec<u32>, free: u32, key: Key, out: Vec<usize>, stop: Vec<usize>, lost: bool }

// Instructions sur huit fois 16 bits, puis quatre fois 32.
const ADD8: u32 = 0x4E60_8400;
const SUB8: u32 = 0x6E60_8400;
const SQSUB8: u32 = 0x4E60_2C00;
const MUL8: u32 = 0x4E60_9C00;
const MLA8: u32 = 0x4E60_9400;
const SMAX8: u32 = 0x4E60_6400;
const SMIN8: u32 = 0x4E60_6C00;
const CMGT8: u32 = 0x4E60_3400;
const CMGE8: u32 = 0x4E60_3C00;
const SQRDMULH8: u32 = 0x6E60_B400;
const UZP1: u32 = 0x4E40_1800;
const ZIP1: u32 = 0x4E40_3800;
const ZIP2: u32 = 0x4E40_7800;
const ADD4: u32 = 0x4EA0_8400;
const SUB4: u32 = 0x6EA0_8400;
const MUL4: u32 = 0x4EA0_9C00;
const SMAX4: u32 = 0x4EA0_6400;
const SMIN4: u32 = 0x4EA0_6C00;
const UMIN4: u32 = 0x6EA0_6C00;
const CMGT4: u32 = 0x4EA0_3400;
const CMGE4: u32 = 0x4EA0_3C00;
const CMEQ4: u32 = 0x6EA0_8C00;
const USHL4: u32 = 0x6EA0_4400;
const FADD4: u32 = 0x4E20_D400;
const FMUL4: u32 = 0x6E20_DC00;
const FDIV4: u32 = 0x6E20_FC00;
const FMAXNM4: u32 = 0x4E20_C400;
const FCVTZS4: u32 = 0x4EA1_B800;
const FCVTMS4: u32 = 0x4E21_B800;
const SCVTF4: u32 = 0x4E21_D800;
const AND: u32 = 0x4E20_1C00;
const ORR: u32 = 0x4EA0_1C00;
const EOR: u32 = 0x6E20_1C00;
const BIC: u32 = 0x4E60_1C00;
const BSL: u32 = 0x6E60_1C00;
const BIT: u32 = 0x6EA0_1C00;
const NOT: u32 = 0x6E20_5800;

impl Pen {
    fn put(&mut self, w: u32) { self.a.push(w) }
    fn op(&mut self, code: u32, d: u32, n: u32, m: u32) { self.put(code | m << 16 | n << 5 | d) }
    fn un(&mut self, code: u32, d: u32, n: u32) { self.put(code | n << 5 | d) }
    fn new(&mut self) -> u32 {
        let r = self.free.trailing_zeros();
        // Plus de place : ce réglage restera à la voie ordinaire.
        if r == 32 { self.lost = true; return 31 }
        self.free &= !(1 << r);
        r
    }
    fn drop(&mut self, r: u32) { if r > 7 { self.free |= 1 << r } }
    fn done(&mut self, v: Val) { if v.own { self.drop(v.r) } }
    // Décalages : `e` = 16 ou 32 bits.
    fn shl(&mut self, d: u32, n: u32, e: u32, s: u32) { self.put(0x4F00_5400 | (e + s) << 16 | n << 5 | d) }
    fn ushr(&mut self, d: u32, n: u32, e: u32, s: u32) { self.put(0x6F00_0400 | (2 * e - s) << 16 | n << 5 | d) }
    fn sshr(&mut self, d: u32, n: u32, e: u32, s: u32) { self.put(0x4F00_0400 | (2 * e - s) << 16 | n << 5 | d) }
    fn sli(&mut self, d: u32, n: u32, e: u32, s: u32) { self.put(0x6F00_5400 | (e + s) << 16 | n << 5 | d) }
    fn movi8(&mut self, d: u32, v: u32) { self.put(0x4F00_8400 | (v >> 5) << 16 | (v & 31) << 5 | d) }
    fn movi4(&mut self, d: u32, v: u32) { self.put(0x4F00_0400 | (v >> 5) << 16 | (v & 31) << 5 | d) }
    fn load(&mut self, d: u32, base: u32, off: usize) { self.put(0x3DC0_0000 | (off as u32 / 16) << 10 | base << 5 | d) }
    fn store(&mut self, d: u32, base: u32, off: usize) { self.put(0x3D80_0000 | (off as u32 / 16) << 10 | base << 5 | d) }
    fn pair(&mut self, load: bool, a: u32, b: u32, base: u32) { self.put(if load { 0xAD40_0000 } else { 0xAD00_0000 } | b << 10 | base << 5 | a) }
    fn slot(&mut self, d: u32, k: u32) { self.load(d, BANK, k as usize * 16) }
    fn mov(&mut self, d: u32, n: u32) { self.op(ORR, d, n, n) }
    /// Passe au groupe suivant si aucun pixel ne reste.
    fn leave_if_none(&mut self, live: u32) {
        self.un(0x6E70_A800, 0, live); // umaxv h0, live.8h
        self.put(0x1E26_0009); // fmov w9, s0
        self.out.push(self.a.len());
        self.put(0x3400_0009); // cbz w9
    }
    /// Valeur `k` de la ligne aux huit pixels : bord + pente * position.
    fn line(&mut self, k: usize, fx: [u32; 2]) -> [u32; 2] { self.along(offset_of!(Row, start) + k * 16, fx) }
    fn along(&mut self, from: usize, fx: [u32; 2]) -> [u32; 2] {
        let s = self.new();
        self.load(s, ROW, from);
        let r = [self.new(), self.new()];
        for i in 0..2 { self.put(0x4F80_9000 | 1 << 21 | s << 16 | fx[i] << 5 | r[i]) } // fmul r, fx, s[1]
        self.put(0x4E04_0400 | s << 5 | s); // dup s.4s, s.s[0]
        for i in 0..2 { self.op(FADD4, r[i], s, r[i]) }
        self.drop(s);
        r
    }
    /// Place dans la texture, en 32es de texel : s et t.
    fn place(&mut self, from: usize, fx: [u32; 2]) -> ([u32; 2], [u32; 2]) {
        let (u, v) = (self.along(from, fx), self.along(from + 16, fx));
        if self.key.persp {
            let wide = self.along(from + 32, fx);
            self.put(0x4F03_F600); // fmov v0.4s, #1.0
            self.put(0x52A8_E009); // mov w9, #0x47000000 : 32768
            self.put(0x4E04_0C00 | 9 << 5 | 1);
            (self.slot(2, UMIN), self.slot(3, UMAX));
            for i in 0..2 {
                self.op(FMAXNM4, wide[i], wide[i], 0);
                self.op(FDIV4, wide[i], 1, wide[i]);
                for c in [u[i], v[i]] { self.op(FMUL4, c, c, wide[i]); self.un(FCVTZS4, c, c); self.op(SMAX4, c, c, 2); self.op(SMIN4, c, c, 3) }
            }
            for r in wide { self.drop(r) }
        } else { for c in u.into_iter().chain(v) { self.un(FCVTMS4, c, c) } }
        (u, v)
    }
    /// Plus la surface est loin, plus on prend une petite version de la texture. Rend la part de la
    /// seconde version ; s'arrête si l'un des pixels n'est pas dans la tranche prévue.
    fn distance(&mut self, l: Lod, fx: [u32; 2], u: [u32; 2], v: [u32; 2], live: u32) -> Option<Val> {
        let d = [self.new(), self.new()];
        for side in 0..2 {
            let (a, b) = self.place(offset_of!(Row, near) + side * 48, fx);
            for i in 0..2 {
                self.op(0x4EA0_7400, a[i], a[i], u[i]); // sabd
                self.op(0x4EA0_7400, b[i], b[i], v[i]);
                self.op(SMAX4, a[i], a[i], b[i]);
                if side == 0 { self.mov(d[i], a[i]) } else { self.op(SMAX4, d[i], d[i], a[i]) }
            }
            for r in a.into_iter().chain(b) { self.drop(r) }
        }
        let splat = |s: &mut Self, r: u32, v: u32| { s.put(0x5280_0000 | v << 5 | 9); s.put(0x4E04_0C00 | 9 << 5 | r) };
        let [lo, hi] = l.span();
        if hi < 0x8000 { splat(self, 0, hi) }
        if lo > 0 { splat(self, 1, lo) }
        for i in 0..2 {
            // v2, v3 : les pixels hors de la tranche.
            let r = 2 + i as u32;
            if hi < 0x8000 { self.op(CMGE4, r, d[i], 0) }
            if lo > 0 { let t = if hi < 0x8000 { 4 } else { r }; self.op(CMGT4, t, 1, d[i]); if t == 4 { self.op(ORR, r, r, 4) } }
        }
        self.op(UZP1, 2, 2, 3);
        self.op(AND, 0, 2, live);
        self.un(0x6E70_A800, 0, 0);
        self.put(0x1E26_0009);
        self.stop.push(self.a.len());
        self.put(0x3500_0009); // cbnz w9
        let (r, near) = (d[0], l.near && (l.sharpen || l.detail));
        if near {
            self.slot(0, MIN_LEVEL);
            for d in d { self.op(SMAX4, d, d, 0); self.shl(d, d, 32, 3) }
            self.op(UZP1, r, d[0], d[1]);
            if l.sharpen { self.put(0x4F00_A420); self.op(SUB8, r, r, 0) } // movi v0.8h, #1, lsl #8
        } else if l.last { self.movi8(r, 255) } else if l.near { self.movi8(r, 0) } else {
            let up = l.level as u32;
            for d in d { if up < 3 { self.shl(d, d, 32, 3 - up) } else if up > 3 { self.ushr(d, d, 32, up - 3) } }
            self.op(UZP1, r, d[0], d[1]);
            self.movi8(0, 255);
            self.op(AND, r, r, 0);
        }
        self.drop(d[1]);
        Some(Val { r, lo: if near && l.sharpen { -256 } else { 0 }, hi: 255, own: false })
    }
    fn position(&mut self) -> [u32; 2] {
        let r = [self.new(), self.new()];
        self.put(0x4E04_0C00 | X << 5); // dup v0.4s, w2
        (self.slot(1, FOUR0), self.slot(2, FOUR1));
        for i in 0..2 { self.op(ADD4, r[i], 0, i as u32 + 1); self.un(SCVTF4, r[i], r[i]) }
        r
    }

    fn write(&mut self) {
        let k = self.key.clone();
        // Entrée : ranger ce qui appartient à l'appelant.
        self.put(0xD101_03FF); // sub sp, sp, #64
        for i in 0..4 { self.put(0x6D00_0000 | (i * 2) << 15 | (9 + i * 2) << 10 | 31 << 5 | (8 + i * 2)) }
        for (r, off) in [(BANK, offset_of!(Row, bank)), (X, offset_of!(Row, x)), (COLOR, offset_of!(Row, color)), (DEPTH, offset_of!(Row, depth)), (SEEN, offset_of!(Row, seen)), (ZSEEN, offset_of!(Row, seen) + 8), (TEXEL, offset_of!(Row, tex)), (TEXEL + 1, offset_of!(Row, tex) + 8)] {
            self.put(0xF940_0000 | (off as u32 / 8) << 10 | ROW << 5 | r);
        }
        let top = self.a.len();
        // Les pixels de la ligne, parmi ces huit.
        let live = self.new();
        self.put(0xF940_0000 | (offset_of!(Row, to) as u32 / 8) << 10 | ROW << 5 | 9);
        self.put(0xCB00_0000 | X << 16 | 9 << 5 | 9);
        self.put(0x5280_0100 | 10); // mov w10, #8
        self.put(0xF100_213F); // cmp x9, #8
        self.put(0x9A8A_B129); // csel x9, x9, x10, lt
        self.put(0x4E02_0C00 | 9 << 5); // dup v0.8h, w9
        self.slot(1, LANES);
        self.op(CMGT8, live, 0, 1);
        if !k.fine {
            // La ligne commence peut-être un pixel plus loin.
            self.put(0xF940_0000 | (offset_of!(Row, from) as u32 / 8) << 10 | ROW << 5 | 9);
            self.put(0xCB00_0000 | X << 16 | 9 << 5 | 9);
            self.put(0x937F_FC00 | 9 << 5 | 10); // asr x10, x9, #63
            self.put(0x8A2A_0000 | 9 << 5 | 9); // bic x9, x9, x10
            self.put(0x4E02_0C00 | 9 << 5);
            self.op(CMGE8, 0, 1, 0);
            self.op(AND, live, live, 0);
        }
        let shades = |k: &Key| { let mut s = [false; 4]; for m in &k.mix[2 - k.cycles as usize..] { for r in m { let [a, b, c, d] = *r; for v in if a == b || c == ZERO { vec![d] } else { vec![a, b, c, d] } { if (SHADE..ENV).contains(&v) { s[(v - SHADE) as usize] = true } } } } if k.blender.iter().take(k.cycles as usize).any(|b| b[1] == 2) { s[3] = true } if k.copy { [false; 4] } else { s } };
        let shades = shades(&k);
        let mut fx = self.position();

        // --- Relief ---
        if k.z_cmp || k.z_set {
            let z = if k.z_prim { let r = [self.new(), self.new()]; self.slot(r[0], Z_PRIM); self.mov(r[1], r[0]); r } else {
                let r = self.line(7, fx);
                self.movi4(0, 0);
                self.slot(1, FAR);
                for r in r { self.un(FCVTZS4, r, r); self.op(SMAX4, r, r, 0); self.op(SMIN4, r, r, 1) }
                r
            };
            if k.z_cmp {
                // v2, v3 : profondeurs déjà là ; v4, v5 : leur pente.
                if k.fine {
                    self.pair(true, 4, 5, DEPTH);
                    for i in 0..2 { self.ushr(2 + i, 4 + i, 32, 4) }
                    if k.z_mode == 3 { self.movi4(0, 15); for i in 0..2 { self.op(AND, 4 + i, 4 + i, 0) } }
                } else {
                    self.load(6, DEPTH, 0);
                    self.un(0x6E60_0800, 6, 6); // rev32 v6.8h
                    self.un(0x2F10_A400, 4, 6); // uxtl v4.4s, v6.4h
                    self.un(0x6F10_A400, 5, 6);
                    self.unpack_z();
                }
                self.slot(1, FAR);
                if k.z_mode == 3 {
                    // À peine plus loin ou plus près : la même surface.
                    self.load(6, ROW, offset_of!(Row, dz));
                    self.movi4(7, 8);
                    self.movi4(0, 64);
                    for i in 0..2 {
                        self.op(SMAX4, 4 + i, 4 + i, 6);
                        self.op(USHL4, 4 + i, 7, 4 + i);
                        self.op(SMAX4, 4 + i, 4 + i, 0);
                    }
                    for i in 0..2 {
                        self.op(0x4EA0_7400, 6, z[i as usize], 2 + i); // sabd v6.4s
                        self.op(CMGE4, 4 + i, 4 + i, 6);
                        self.op(CMEQ4, 2 + i, 2 + i, 1);
                        self.op(BIC, 2 + i, 4 + i, 2 + i);
                    }
                } else {
                    for i in 0..2 {
                        self.op(CMGT4, 4 + i, 2 + i, z[i as usize]);
                        self.op(CMEQ4, 2 + i, 2 + i, 1);
                        self.op(ORR, 2 + i, 2 + i, 4 + i);
                    }
                }
                self.op(UZP1, 2, 2, 3);
                self.op(AND, live, live, 2);
                self.leave_if_none(live);
            }
            if k.z_set { for i in 0..2 { self.store(z[i], ROW, offset_of!(Row, room) + i * 16) } }
            for r in z { self.drop(r) }
        }

        // --- Ingrédients ---
        let mut reg: [Option<Val>; REGS] = [None; REGS];
        if k.tex.iter().any(|t| t.is_some()) {
            let far = fx;
            if k.exact {
                // Chaque point d'origine garde un seul texel.
                fx = [self.new(), self.new()];
                self.load(0, ROW, offset_of!(Row, step));
                self.put(0x4E04_0400 | 1 << 19 | 1); // dup v1.4s, v0.s[1]
                self.put(0x4E04_0400 | 2 << 19 | 2); // dup v2.4s, v0.s[2]
                for i in 0..2 {
                    self.put(0x4F80_9000 | far[i] << 5 | fx[i]); // fmul fx, far, v0.s[0]
                    self.op(FADD4, fx[i], fx[i], 1);
                    self.un(FCVTZS4, fx[i], fx[i]);
                    self.op(MUL4, fx[i], fx[i], 2);
                    self.un(SCVTF4, fx[i], fx[i]);
                }
            }
            let start = offset_of!(Row, start) + 4 * 16;
            let (u, v) = self.place(start, fx);
            if let Some(l) = k.lod { reg[LOD as usize] = self.distance(l, fx, u, v, live) }
            if k.exact { for r in fx { self.drop(r) } fx = far }
            // Les positions des pixels se recalculent : la place manque.
            for r in fx { self.drop(r) }
            for j in 0..2 {
                let Some(m) = k.tex[j] else { continue };
                let o = self.sample(j as u32, m, u, v, k.filter);
                for (c, r) in o.into_iter().enumerate() { reg[[TEX0, TEX1][j] as usize + c] = Some(Val { r, lo: 0, hi: 255, own: false }) }
            }
            for r in u.into_iter().chain(v) { self.drop(r) }
            if shades.contains(&true) { fx = self.position() }
        }
        for c in 0..4 {
            if !shades[c] { continue }
            let [a, b] = self.line(c, fx);
            (self.un(FCVTZS4, a, a), self.un(FCVTZS4, b, b));
            (self.un(0x0E61_4800, a, a), self.un(0x4E61_4800, a, b)); // sqxtn, sqxtn2
            (self.un(0x2E21_2800, a, a), self.un(0x2F08_A400, a, a)); // sqxtun, uxtl
            self.drop(b);
            reg[SHADE as usize + c] = Some(Val { r: a, lo: 0, hi: 255, own: false });
        }
        if shades.contains(&true) || k.tex.iter().all(|t| t.is_none()) { for r in fx { self.drop(r) } }

        // --- Mélange ---
        let zero = self.new();
        self.movi8(zero, 0);
        let nothing = Val { r: zero, lo: 0, hi: 0, own: false };
        for r in reg.iter_mut().take(PRIM as usize) { r.get_or_insert(nothing); }
        let mut out: [Val; 4] = std::array::from_fn(|c| reg[TEX0 as usize + c].unwrap());
        if !k.copy {
            for pass in 2 - k.cycles as usize..2 {
                let mut made = [nothing; 4];
                for c in 0..4 {
                    made[c] = self.mix(k.mix[pass][c], &reg);
                    // Ce qui ne servira plus rend sa place.
                    let later = |i: usize| k.mix[pass][c + 1..].iter().chain(if pass == 0 { &k.mix[1][..] } else { &[] }).any(|m| m.contains(&(i as u8))) || i == SHADE as usize + 3 && k.blender.iter().any(|b| b[1] == 2);
                    for i in TEX0 as usize..PRIM as usize + 8 {
                        let Some(v) = reg[i] else { continue };
                        if v.r == zero || later(i) || made.iter().any(|m| m.r == v.r) || reg[..4].iter().flatten().any(|m| m.r == v.r) { continue }
                        self.drop(v.r);
                        reg[i] = Some(nothing);
                    }
                }
                for c in 0..4 { let old = reg[c].replace(made[c]).unwrap(); if made.iter().all(|m| m.r != old.r) && !(4..REGS).any(|i| reg[i].is_some_and(|v| v.r == old.r)) && old.r != zero { self.drop(old.r) } }
            }
            out = std::array::from_fn(|c| reg[c].unwrap());
            for c in 0..4 {
                let v = out[c];
                if v.lo >= 0 && v.hi <= 255 { continue }
                let d = self.new();
                (self.un(0x2E21_2800, d, v.r), self.un(0x2F08_A400, d, d));
                out[c] = Val { r: d, lo: 0, hi: 255, own: false };
            }
        }
        let mut alpha = out[3].r;
        if k.cvg_alpha {
            // La copie fine n'adoucit pas les bords : elle coupe au milieu de la transparence.
            self.movi8(0, if k.fine && !k.force { 96 } else { 32 });
            self.op(CMGE8, 0, alpha, 0);
            self.op(AND, live, live, 0);
        }
        if k.alpha_cvg && !k.cvg_alpha { alpha = 7; self.movi8(7, 255) }
        if k.alpha_test == 1 {
            self.slot(0, LEAST);
            self.op(CMGE8, 0, alpha, 0);
            self.op(AND, live, live, 0);
        }
        if k.cvg_alpha || k.alpha_test == 1 { self.leave_if_none(live) }

        // --- Transparence --- : v0 à v3 de travail, le résultat dans v4, v5, v6.
        let shade = reg[SHADE as usize + 3].unwrap_or(nothing).r;
        let mut px = [out[0].r, out[1].r, out[2].r];
        // L'image de destination, relue pour les pixels à ne pas toucher et pour la transparence.
        let old = [self.new(), self.new()];
        if k.fine { self.pair(true, old[0], old[1], COLOR) } else { self.load(old[0], COLOR, 0); self.un(0x6E60_0800, old[0], old[0]) }
        if !k.copy {
            let mut mem = [zero; 3];
            if k.memory {
                mem = std::array::from_fn(|_| self.new());
                if k.fine {
                    (self.mov(2, old[0]), self.mov(3, old[1]));
                    (self.slot(0, PICK0), self.slot(1, PICK1));
                    self.op(0x4E00_2000, 0, 2, 0); // tbl v0.16b, {v2, v3}, v0
                    self.op(0x4E00_2000, 1, 2, 1);
                    (self.un(0x2F08_A400, mem[0], 0), self.un(0x6F08_A400, mem[1], 0), self.un(0x2F08_A400, mem[2], 1));
                } else {
                    for (c, up) in [0, 5, 10].into_iter().enumerate() {
                        let n = if up == 0 { old[0] } else { self.shl(0, old[0], 16, up); 0 };
                        self.ushr(0, n, 16, 11);
                        self.shl(mem[c], 0, 16, 3);
                        self.put(0x6F00_1400 | (32 - 2) << 16 | mem[c]); // usra mem, v0, #2
                    }
                }
            }
            for pass in 0..k.cycles as usize {
                let [p, a, m, b] = k.blender[pass];
                let last = pass + 1 == k.cycles as usize;
                let to = [4u32, 5, 6];
                if last && !k.force {
                    match p { 0 => {} 1 => px = mem, 2 => for c in 0..3 { self.slot(to[c], BLEND + c as u32) }, _ => for c in 0..3 { self.slot(to[c], FOG + c as u32) } }
                    if p >= 2 { px = to }
                    break;
                }
                // v3 : part du dessus ; v2 : part du dessous.
                let up = if k.fine { 8 } else { 5 };
                match a { 0 => self.mov(3, alpha), 1 => self.slot(3, FOG + 3), 2 => self.mov(3, shade), _ => self.movi8(3, 0) }
                if k.fine { self.put(0x6F00_1400 | (32 - 7) << 16 | 3 << 5 | 3) } else { self.ushr(3, 3, 16, 3) } // usra v3, v3, #7
                match b {
                    0 => { if k.fine { self.put(0x4F00_A422) } else { self.movi8(2, 32) } self.op(SUB8, 2, 2, 3) } // movi v2.8h, #1, lsl #8
                    3 if !k.fine => self.movi8(2, 1),
                    _ => {}
                }
                let src = |s: &mut Self, i: u8, c: usize, t: u32, px: [u32; 3]| match i { 0 => px[c], 1 => mem[c], 2 => { s.slot(t, BLEND + c as u32); t } _ => { s.slot(t, FOG + c as u32); t } };
                for c in 0..3 {
                    let (p, m) = (src(self, p, c, 0, px), src(self, m, c, 1, px));
                    // Le dessous d'abord : le dessus peut déjà être dans le registre d'arrivée.
                    match b {
                        1 | 2 => { self.op(MUL8, 0, p, 3); self.ushr(0, 0, 16, up); self.op(ADD8, 0, 0, m); self.movi8(1, 255); self.op(SMIN8, to[c], 0, 1) }
                        3 if k.fine => { self.op(MUL8, 0, p, 3); self.ushr(to[c], 0, 16, up) }
                        _ => {
                            self.op(MUL8, 1, m, 2);
                            self.op(MLA8, 1, p, 3);
                            self.ushr(to[c], 1, 16, up);
                        }
                    }
                }
                px = to;
            }
        }

        // --- Écriture ---
        let [r, g, b] = px;
        let twice = |s: &mut Self| { s.op(ZIP1, 2, live, live); s.op(ZIP2, 3, live, live) };
        if k.fine {
            (self.mov(0, r), self.sli(0, g, 16, 8));
            (self.mov(1, b), self.put(0x4F00_B400 | 7 << 16 | 31 << 5 | 1)); // orr v1.8h, #0xff, lsl #8
            let c = [self.new(), self.new()];
            (self.op(ZIP1, c[0], 0, 1), self.op(ZIP2, c[1], 0, 1));
            twice(self);
            for i in 0..2 { self.op(BIT, old[i], c[i], 2 + i as u32) }
            self.pair(false, old[0], old[1], COLOR);
            if k.z_set {
                self.load(4, ROW, offset_of!(Row, dz));
                for i in 0..2 { self.load(c[i], ROW, offset_of!(Row, room) + i * 16); self.shl(c[i], c[i], 32, 4); self.op(ORR, c[i], c[i], 4) }
                self.pair(true, 0, 1, DEPTH);
                for i in 0..2 { self.op(BIT, i as u32, c[i], 2 + i as u32) }
                self.pair(false, 0, 1, DEPTH);
            }
        } else {
            self.movi8(0, 1);
            for (v, up) in [(b, 1), (g, 6), (r, 11)] { self.ushr(1, v, 16, 3); self.sli(0, 1, 16, up) }
            twice(self);
            self.keep(0, old[0], live, COLOR, k.seen.then_some(SEEN));
            if k.z_set {
                self.pack_z();
                self.load(1, DEPTH, 0);
                self.un(0x6E60_0800, 1, 1);
                self.keep(0, 1, live, DEPTH, k.seen.then_some(ZSEEN));
            }
        }

        // --- Au suivant ---
        let next = self.a.len();
        for at in std::mem::take(&mut self.out) { self.a[at] |= ((next - at) as u32) << 5 }
        let by = if k.fine { 32 } else { 16 };
        for r in [COLOR, DEPTH] { self.put(0x9100_0000 | by << 10 | r << 5 | r) }
        if k.seen && !k.fine { for r in [SEEN, ZSEEN] { self.put(0x9100_0000 | 32 << 10 | r << 5 | r) } }
        self.put(0x9100_2000 | X << 5 | X); // add x2, x2, #8
        self.put(0xF940_0000 | (offset_of!(Row, to) as u32 / 8) << 10 | ROW << 5 | 9);
        self.put(0xF940_0000 | (offset_of!(Row, limit) as u32 / 8) << 10 | ROW << 5 | 10);
        self.put(0x9100_2000 | X << 5 | 11); // add x11, x2, #8
        self.put(0xEB09_005F); // cmp x2, x9
        self.put(0xFA4A_B160); // ccmp x11, x10, #0, lt
        // « lt » faux : drapeaux à zéro, donc « gt » : on sort.
        let by = top as i64 - self.a.len() as i64;
        self.put(0x5400_0000 | (by as u32 & 0x7_FFFF) << 5 | 13); // b.le
        let end = self.a.len();
        for at in std::mem::take(&mut self.stop) { self.a[at] |= ((end - at) as u32) << 5 }
        self.put(0xF900_0000 | (offset_of!(Row, x) as u32 / 8) << 10 | ROW << 5 | X);
        for i in 0..4 { self.put(0x6D40_0000 | (i * 2) << 15 | (9 + i * 2) << 10 | 31 << 5 | (8 + i * 2)) }
        self.put(0x9101_03FF);
        self.put(0xD65F_03C0);
    }
    /// Écrit huit mots de 16 bits de `v0` par-dessus `old`, et retient les avoir écrits. Les mots vont par paires échangées.
    fn keep(&mut self, new: u32, old: u32, live: u32, at: u32, seen: Option<u32>) {
        self.op(BIT, old, new, live);
        self.un(0x6E60_0800, old, old);
        self.store(old, at, 0);
        let Some(seen) = seen else { return };
        let c = [self.new(), self.new()];
        (self.un(0x2F10_A400, c[0], new), self.un(0x6F10_A400, c[1], new));
        self.pair(true, 4, 5, seen);
        for i in 0..2 { self.un(NOT, c[i], c[i]); self.op(BIT, 4 + i as u32, c[i], 2 + i as u32) }
        self.pair(false, 4, 5, seen);
        for r in c { self.drop(r) }
    }
    /// v4, v5 : profondeurs telles qu'en mémoire ; rend les vraies dans v2, v3 et leur pente dans v4, v5.
    fn unpack_z(&mut self) {
        let (t, seven, base) = (self.new(), self.new(), self.new());
        self.movi4(7, 6);
        self.movi4(seven, 0);
        self.put(0x52A0_0089); // mov w9, #0x40000
        self.put(0x4E04_0C00 | 9 << 5 | base);
        for i in 0..2 {
            let (d, s) = (2 + i, 4 + i);
            self.ushr(t, s, 32, 13); // rang : 0 à 7
            self.shl(d, s, 32, 19);
            self.ushr(d, d, 32, 21); // onze bits
            self.op(SUB4, 6, 7, t);
            self.op(SMAX4, 6, 6, seven);
            self.op(USHL4, d, d, 6);
            self.un(0x6EA0_B800, 6, t); // neg
            self.op(USHL4, 6, base, 6);
            self.op(SUB4, 6, base, 6);
            self.op(ADD4, d, d, 6);
            self.movi4(6, 3);
            self.op(AND, s, s, 6);
            self.shl(s, s, 32, 2);
        }
        for r in [t, seven, base] { self.drop(r) }
    }
    /// Les profondeurs gardées dans la réserve, telles qu'en mémoire, dans v0.
    fn pack_z(&mut self) {
        let (e, s) = (self.new(), self.new());
        let c = [self.new(), self.new()];
        self.load(7, ROW, offset_of!(Row, dz));
        self.ushr(7, 7, 32, 2);
        for i in 0..2 {
            self.load(6, ROW, offset_of!(Row, room) + i * 16);
            self.shl(e, 6, 32, 14);
            self.un(NOT, e, e);
            self.un(0x6EA0_4800, e, e); // clz
            self.movi4(s, 7);
            self.op(UMIN4, e, e, s);
            // Décalage vers la droite : 6 moins le rang, jamais négatif.
            self.movi4(s, 6);
            self.op(SUB4, s, e, s);
            self.movi4(c[i], 0);
            self.op(SMIN4, s, s, c[i]);
            self.op(USHL4, c[i], 6, s);
            self.shl(c[i], c[i], 32, 21);
            self.ushr(c[i], c[i], 32, 19);
            self.sli(c[i], e, 32, 13);
            self.op(ORR, c[i], c[i], 7);
        }
        self.op(UZP1, 0, c[0], c[1]);
        for r in [e, s, c[0], c[1]] { self.drop(r) }
    }

    /// Un ingrédient du mélange : déjà calculé, ou constant.
    fn source(&mut self, v: u8, reg: &[Option<Val>; REGS]) -> Val {
        if let Some(v) = reg[v as usize] { return Val { own: false, ..v } }
        let r = self.new();
        self.slot(r, FIXED + v as u32);
        let hi = match v { ONE => 256, K4 | K5 => 511, ZERO => 0, _ => 255 };
        Val { r, lo: if v == ONE { 256 } else { 0 }, hi, own: true }
    }
    /// (a - b) * c + d, sur huit pixels.
    fn mix(&mut self, [a, b, c, d]: [u8; 4], reg: &[Option<Val>; REGS]) -> Val {
        let mut v = if a == b || c == ZERO { let v = self.source(d, reg); Val { own: false, ..v } } else {
            let r = self.new();
            let (mut lo, mut hi);
            // a - b
            if b == ZERO { let s = self.source(a, reg); self.mov(r, s.r); (lo, hi) = (s.lo, s.hi); self.done(s) }
            else {
                let (s, t) = (self.source(a, reg), self.source(b, reg));
                self.op(SUB8, r, s.r, t.r);
                (lo, hi) = (s.lo - t.hi, s.hi - t.lo);
                (self.done(s), self.done(t));
            }
            if c != ONE {
                // Un produit arrondi, sans quitter les 16 bits.
                let m = self.source(c, reg);
                if lo >= -255 && hi <= 255 { self.shl(r, r, 16, 7); self.op(SQRDMULH8, r, r, m.r) } else { self.shl(r, r, 16, 4); self.shl(0, m.r, 16, 3); self.op(SQRDMULH8, r, r, 0) }
                let e = [lo * m.lo, lo * m.hi, hi * m.lo, hi * m.hi].map(|v| (v + 128) >> 8);
                (lo, hi) = (*e.iter().min().unwrap(), *e.iter().max().unwrap());
                self.done(m);
            }
            if d != ZERO {
                let s = self.source(d, reg);
                self.op(ADD8, r, r, s.r);
                (lo, hi) = (lo + s.lo, hi + s.hi);
                self.done(s);
            }
            Val { r, lo, hi, own: false }
        };
        if v.lo < -128 || v.hi > 383 {
            // La console compte sur neuf bits.
            let r = self.new();
            self.movi8(0, 128);
            self.slot(1, WRAP);
            self.op(ADD8, r, v.r, 0);
            self.op(AND, r, r, 1);
            self.op(SUB8, r, r, 0);
            v = Val { r, lo: -128, hi: 383, own: false };
        }
        v
    }

    /// Lit huit points d'une texture aux places `at`, dans deux registres voisins.
    fn gather(&mut self, at: u32, data: u32, to: u32) {
        let t = self.new();
        self.un(0x9E66_0000, 9, at); // fmov x9, d
        self.un(0x4E18_3C00, 10, at); // umov x10, v.d[1]
        for half in 0..2 {
            let from = 9 + half;
            let d = [to + half, 6, 7, t];
            for (i, d) in d.into_iter().enumerate() {
                match i { 0 => self.put(0x1200_3C00 | from << 5 | 11), 3 => self.put(0xD370_FC00 | from << 5 | 11), _ => self.put(0xD340_0000 | (i as u32 * 16) << 16 | (i as u32 * 16 + 15) << 10 | from << 5 | 11) }
                self.put(0xBC60_7800 | 11 << 16 | data << 5 | d); // ldr s, [data, x11, lsl #2]
            }
            self.op(0x4E80_3800, d[0], d[0], 7); // zip1 .4s
            self.op(0x4E80_3800, 6, 6, t);
            self.op(0x4E80_3800, d[0], d[0], 6);
        }
        self.drop(t);
    }
    /// Position, voisine et reste sur un axe.
    fn axis(&mut self, k: usize, m: Map, p: [u32; 2], slots: u32, both: bool) -> [u32; 3] {
        let (a, sh) = (self.new(), m.shift[k] as u32);
        let at = slots + k as u32 * 4;
        if sh < 11 {
            let mut p = p;
            if sh > 0 { for i in 0..2 { self.sshr(i as u32, p[i], 32, sh); p[i] = i as u32 } }
            if m.low[k] { self.slot(2, at); for i in 0..2 { self.op(SUB4, i as u32, p[i], 2); p[i] = i as u32 } }
            if m.clamp[k] { self.un(0x0E61_4800, a, p[0]); self.un(0x4E61_4800, a, p[1]) } else { self.op(UZP1, a, p[0], p[1]) }
        } else {
            self.op(UZP1, a, p[0], p[1]);
            self.shl(a, a, 16, 16 - sh);
            if m.low[k] { self.slot(2, at); self.op(if m.clamp[k] { SQSUB8 } else { SUB8 }, a, a, 2) }
        }
        if m.clamp[k] { self.movi8(0, 0); self.slot(1, at + 1); self.op(SMAX8, a, a, 0); self.op(SMIN8, a, a, 1) }
        let (b, f) = (self.new(), self.new());
        if both { self.movi8(0, 31); self.op(AND, f, a, 0) }
        self.sshr(a, a, 16, 5);
        if both { self.movi8(0, 1); self.op(ADD8, b, a, 0); if m.clamp[k] { self.slot(0, at + 2); self.op(SMIN8, b, b, 0) } }
        let bits = m.mask[k] as u32;
        if bits > 0 {
            for r in [a, b].into_iter().take(1 + both as usize) {
                if m.mirror[k] { self.shl(0, r, 16, 15 - bits); self.sshr(0, 0, 16, 15); self.op(EOR, r, r, 0) }
                self.slot(1, at + 3);
                self.op(AND, r, r, 1);
            }
        }
        [a, b, f]
    }
    fn sample(&mut self, j: u32, m: Map, u: [u32; 2], v: [u32; 2], filter: u8) -> [u32; 4] {
        let slots = TEX + PER * j;
        let both = filter != 0;
        let [s0, s1, sf] = self.axis(0, m, u, slots, both);
        let [t0, t1, tf] = self.axis(1, m, v, slots, both);
        self.slot(0, slots + 8);
        if !both {
            self.op(MLA8, s0, t0, 0);
            for r in [s1, sf, t0, t1, tf] { self.drop(r) }
            self.gather(s0, TEXEL + j, 0);
            self.drop(s0);
            (self.slot(2, PICK0), self.slot(3, PICK1));
            (self.op(0x4E00_2000, 2, 0, 2), self.op(0x4E00_2000, 3, 0, 3));
            let o = std::array::from_fn(|_| self.new());
            for c in 0..4 { self.un(if c % 2 == 0 { 0x2F08_A400 } else { 0x6F08_A400 }, o[c], 2 + c as u32 / 2) }
            return o;
        }
        // La console ne mélange que trois points voisins : le coin le plus proche, et ses deux voisins.
        let far = self.new();
        self.movi8(1, 32);
        self.op(ADD8, far, sf, tf);
        self.op(CMGE8, far, far, 1);
        // Le coin choisi va dans s0, t0 ; les voisins dans s1, t1 ; les restes se comptent depuis le coin.
        for (a, b, f) in [(s0, s1, sf), (t0, t1, tf)] {
            self.op(EOR, 2, a, b);
            self.op(AND, 2, 2, far);
            (self.op(EOR, a, a, 2), self.op(EOR, b, b, 2));
            self.op(SUB8, 3, 1, f);
            self.op(BIT, f, 3, far);
        }
        self.drop(far);
        // Places des trois points : même ligne, voisin sur la ligne, voisin sur la colonne.
        (self.op(MUL8, t0, t0, 0), self.op(MUL8, t1, t1, 0));
        (self.op(ADD8, s1, s1, t0), self.op(ADD8, t1, t1, s0), self.op(ADD8, s0, s0, t0));
        self.drop(t0);
        self.gather(s0, TEXEL + j, 0);
        self.gather(s1, TEXEL + j, 2);
        self.gather(t1, TEXEL + j, 4);
        for r in [s0, s1, t1] { self.drop(r) }
        (self.slot(6, PICK0), self.slot(7, PICK1));
        // Rouge et vert dans l'un, bleu et opacité dans l'autre, pour chacun des trois points.
        let p: [[u32; 2]; 3] = std::array::from_fn(|_| [self.new(), self.new()]);
        for (i, p) in p.iter().enumerate() { for c in 0..2 { self.op(0x4E00_2000, p[c], i as u32 * 2, 6 + c as u32) } }
        let o = [self.new(), self.new(), self.new(), 5];
        for c in 0..4 {
            let (h, up) = (c / 2, (c as u32 % 2) << 30);
            self.op(0x2E20_2000 | up, 0, p[1][h], p[0][h]); // usubl
            self.op(0x2E20_2000 | up, 1, p[2][h], p[0][h]);
            self.op(MUL8, 0, 0, sf);
            self.op(MLA8, 0, 1, tf);
            self.put(0x4F00_2400 | (32 - 5) << 16); // srshr v0.8h, v0.8h, #5
            self.op(0x2E20_1000 | up, o[c], 0, p[0][h]); // uaddw
        }
        for r in p.into_iter().flatten().chain([sf, tf]) { self.drop(r) }
        let last = self.new();
        self.mov(last, 5);
        [o[0], o[1], o[2], last]
    }
}
