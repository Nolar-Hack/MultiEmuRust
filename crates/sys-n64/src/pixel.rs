//! Fabrication des pixels, huit à la fois : relief, texture, mélange des couleurs, transparence.
//!
//! Comportement d'après ares et parallel-rdp (voir THIRD-PARTY.md).

use crate::chip::Patch;
use crate::ram::{Block, Ram};
use std::sync::Arc;

pub const N: usize = 8;
pub type L = [i32; N];

macro_rules! lanes { (|$n:ident| $x:expr) => {{ let mut o = [0; N]; #[allow(clippy::needless_range_loop)] for $n in 0..N { o[$n] = $x } o }} }

macro_rules! flanes { (|$n:ident| $x:expr) => {{ let mut o = [0f32; N]; #[allow(clippy::needless_range_loop)] for $n in 0..N { o[$n] = $x } o }} }

/// Une image en mémoire où la console dessine, et sa copie plus fine.
pub struct Target {
    pub addr: u32,
    /// Largeur en pixels, octets par pixel.
    pub pitch: u32,
    pub bytes: u32,
    pub rows: u32,
    pub scale: u32,
    /// Ce que la console a dessiné en dernier : si la mémoire dit autre chose, le jeu y a écrit
    /// lui-même et la copie fine ne vaut plus rien à cet endroit.
    pub seen: Block,
    pub fine: Block,
    /// Une image de profondeurs plutôt que de couleurs.
    pub depth: bool,
    /// La copie fine est chez la puce graphique.
    pub apart: bool,
}

impl Target {
    pub fn new(addr: u32, pitch: u32, bytes: u32, rows: u32, scale: u32, depth: bool, apart: bool) -> Self {
        let n = (pitch * rows) as usize;
        let size = |n: usize| (n * 4).next_power_of_two().max(64);
        Self { addr, pitch, bytes, rows, scale, depth, apart, seen: Block::new(size(n)), fine: Block::new(size(if apart { 0 } else { n * (scale * scale) as usize })) }
    }
    #[inline(always)]
    pub fn raw(&self, ram: &Ram, i: u32) -> u32 {
        let a = self.addr + i * self.bytes;
        match self.bytes { 1 => ram.r8(a) as u32, 2 => ram.r16(a) as u32, _ => ram.r32(a) }
    }
    /// Finesse de la copie que le processeur tient lui-même.
    #[inline(always)]
    pub fn own(&self) -> u32 { if self.apart { 0 } else { self.scale } }
    /// Reprend dans la copie fine ce que le jeu a écrit lui-même sur cette ligne ; `patch` : pour la puce.
    pub fn refresh(&self, ram: &Ram, y: u32, patch: Option<&Patch>) {
        if y >= self.rows { return }
        let s = self.scale;
        let mut runs: Vec<(u32, Vec<u32>)> = vec![];
        for x in 0..self.pitch {
            let i = y * self.pitch + x;
            let v = self.raw(ram, i);
            // Le bit du haut distingue « jamais vu » de zéro.
            if self.seen.get32(i as usize * 4) == !v { continue }
            self.seen.set32(i as usize * 4, !v);
            let f = if self.depth { unpack_z(v as i32) << 4 | ((v & 3) << 2) as i32 } else { (full(v, self.bytes) | 0xFF00_0000) as i32 } as u32;
            if patch.is_some() {
                let v = if self.depth { unpack_z(v as i32) as u32 } else { f };
                match runs.last_mut() { Some(r) if r.0 + r.1.len() as u32 == i => r.1.push(v), _ => runs.push((i, vec![v])) }
                continue
            }
            for j in 0..s {
                let row = (y * s + j) * self.pitch * s + x * s;
                for k in 0..s { self.fine.set32((row + k) as usize * 4, f) }
            }
        }
        if let Some(p) = patch && !runs.is_empty() { p.0.lock().unwrap_or_else(|e| e.into_inner()).append(&mut runs) }
    }
}

/// Un pixel de la console en couleurs complètes, rouge en premier.
#[inline(always)]
pub fn full(v: u32, bytes: u32) -> u32 {
    match bytes {
        1 => 0xFF00_0000 | v * 0x10101,
        2 => {
            let (r, g, b) = (v >> 11 & 31, v >> 6 & 31, v >> 1 & 31);
            (v & 1) * 0xFF00_0000 | (b << 3 | b >> 2) << 16 | (g << 3 | g >> 2) << 8 | (r << 3 | r >> 2)
        }
        _ => v.swap_bytes(),
    }
}

const Z_SHIFT: [i32; 8] = [6, 5, 4, 3, 2, 1, 0, 0];
const Z_BASE: [i32; 8] = [0, 0x20000, 0x30000, 0x38000, 0x3C000, 0x3E000, 0x3F000, 0x3F800];
#[inline(always)]
pub fn unpack_z(v: i32) -> i32 { let e = (v >> 13 & 7) as usize; ((v >> 2 & 0x7FF) << Z_SHIFT[e]) + Z_BASE[e] }
#[inline(always)]
pub fn pack_z(z: i32, dz: i32) -> u32 {
    let e = ((!(z << 14) as u32).leading_zeros() as usize).min(7);
    (e as u32) << 13 | ((z >> Z_SHIFT[e] & 0x7FF) as u32) << 2 | (dz >> 2) as u32
}

// --- Textures ---

/// Une texture prête à lire, avec sa façon de se répéter.
#[derive(Clone)]
pub struct Tex {
    pub data: Arc<Vec<u32>>,
    pub width: i32,
    /// Premier point, étendue avant de revenir au début, et rang (0 ou 1) des lignes impaires, rangées 2048 points plus loin.
    pub from: i32, pub wrap: i32, pub odd: i32,
    pub shift: [i32; 2],
    pub mask: [i32; 2],
    pub mirror: [bool; 2],
    pub clamp: [bool; 2],
    /// Coin de départ en 32es de texel, et dernière position permise.
    pub low: [i32; 2],
    pub last: [i32; 2],
    /// Couleurs vidéo, à convertir.
    pub yuv: bool,
}

impl Tex {
    /// Position entière, voisine et reste, sur un axe.
    #[inline(always)]
    fn axis(&self, k: usize, v: &L) -> (L, L, L) {
        let sh = self.shift[k];
        let mut v = if sh < 11 { lanes!(|n| v[n] >> sh) } else { lanes!(|n| (v[n] << (16 - sh)) as i16 as i32) };
        let low = self.low[k];
        for n in 0..N { v[n] -= low }
        if self.clamp[k] { let last = self.last[k] << 5; for n in 0..N { v[n] = v[n].clamp(0, last) } }
        let mut a = lanes!(|n| v[n] >> 5);
        let mut b = lanes!(|n| a[n] + 1);
        if self.clamp[k] { let last = self.last[k]; for n in 0..N { b[n] = b[n].min(last) } }
        let m = self.mask[k];
        if m > 0 {
            let all = (1 << m) - 1;
            if self.mirror[k] { for n in 0..N { a[n] ^= -(a[n] >> m & 1); b[n] ^= -(b[n] >> m & 1) } }
            for n in 0..N { a[n] &= all; b[n] &= all }
        }
        (a, b, lanes!(|n| v[n] & 31))
    }

    #[inline(always)]
    fn at(&self, s: i32, t: i32) -> u32 {
        let i = ((t * self.width + s + self.from & self.wrap) + ((t & self.odd) << 11)) as usize;
        self.data.get(i).copied().unwrap_or(0)
    }

    #[inline(always)]
    pub fn sample(&self, s: &L, t: &L, filter: u8) -> [L; 4] {
        let (s0, s1, sf) = self.axis(0, s);
        let (t0, t1, tf) = self.axis(1, t);
        let split = |c: &[u32; N]| -> [L; 4] { [lanes!(|n| (c[n] & 255) as i32), lanes!(|n| (c[n] >> 8 & 255) as i32), lanes!(|n| (c[n] >> 16 & 255) as i32), lanes!(|n| (c[n] >> 24) as i32)] };
        if filter == 0 { return split(&std::array::from_fn(|n| self.at(s0[n], t0[n]))) }
        if filter == 2 {
            let a = split(&std::array::from_fn(|n| self.at(s0[n], t0[n])));
            let b = split(&std::array::from_fn(|n| self.at(s1[n], t0[n])));
            let c = split(&std::array::from_fn(|n| self.at(s0[n], t1[n])));
            let d = split(&std::array::from_fn(|n| self.at(s1[n], t1[n])));
            return std::array::from_fn(|k| {
                let (a, b, c, d) = (&a[k], &b[k], &c[k], &d[k]);
                lanes!(|n| ((a[n] * (32 - sf[n]) + b[n] * sf[n]) * (32 - tf[n]) + (c[n] * (32 - sf[n]) + d[n] * sf[n]) * tf[n] + 512) >> 10)
            });
        }
        // La console ne mélange que trois points voisins : le coin le plus proche, et ses deux voisins.
        let far = lanes!(|n| -((sf[n] + tf[n] >= 32) as i32));
        let w = self.width;
        let swap = |a: &L, b: &L| lanes!(|n| a[n] ^ (a[n] ^ b[n]) & far[n]);
        let (sa, sb, ta, tb) = (swap(&s0, &s1), swap(&s1, &s0), swap(&t0, &t1), swap(&t1, &t0));
        let (ra, rb) = (lanes!(|n| ta[n].wrapping_mul(w) + self.from), lanes!(|n| tb[n].wrapping_mul(w) + self.from));
        let (ia, ib, ic) = (lanes!(|n| (ra[n] + sa[n] & self.wrap) + ((ta[n] & self.odd) << 11)), lanes!(|n| (ra[n] + sb[n] & self.wrap) + ((ta[n] & self.odd) << 11)), lanes!(|n| (rb[n] + sa[n] & self.wrap) + ((tb[n] & self.odd) << 11)));
        let get = |i: &L| -> [[u8; 4]; N] { std::array::from_fn(|n| self.data.get(i[n] as usize).copied().unwrap_or(0).to_le_bytes()) };
        let (a, b, c) = (get(&ia), get(&ib), get(&ic));
        // Poids vers chaque voisin, comptés depuis le coin choisi. Tout tient sur seize bits.
        let turn = |f: &L| lanes!(|n| (f[n] ^ far[n]) - far[n] + (far[n] & 32));
        let (wx, wy) = (turn(&sf), turn(&tf));
        let mut o = [[0i16; N]; 4];
        for k in 0..4 {
            for n in 0..N {
                let v = a[n][k] as i16;
                o[k][n] = v + ((wx[n] as i16 * (b[n][k] as i16 - v) + wy[n] as i16 * (c[n][k] as i16 - v) + 16) >> 5);
            }
        }
        std::array::from_fn(|k| lanes!(|n| o[k][n] as i32))
    }
}

// --- Réglages d'un dessin ---

/// Cases du tableau des couleurs où pioche le mélangeur.
pub const COMBINED: u8 = 0;
pub const TEX0: u8 = 4;
pub const TEX1: u8 = 8;
pub const PRIM: u8 = 12;
pub const SHADE: u8 = 16;
pub const ENV: u8 = 20;
pub const ONE: u8 = 24;
pub const ZERO: u8 = 25;
pub const NOISE: u8 = 26;
pub const LOD: u8 = 27;
pub const PRIM_LOD: u8 = 28;
pub const K4: u8 = 29;
pub const K5: u8 = 30;
pub const CENTER: u8 = 31;
pub const WIDTH: u8 = 34;
pub const REGS: usize = 37;

/// Pour chaque voie (rouge, vert, bleu, opacité) : (a - b) * c + d.
pub type Mix = [[u8; 4]; 4];

impl Style {
    /// Le tableau où pioche le mélangeur, ses couleurs fixes déjà en place.
    pub fn table(&self) -> [L; REGS] { let mut r = [[0; N]; REGS]; for k in PRIM as usize..REGS { r[k] = [self.fixed[k]; N] } r }
}

/// Le code écrit sur mesure pour un réglage, et ses constantes : image d'origine, puis copie fine.
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
pub struct Kit { pub tiles: [usize; 2], pub codes: [Option<crate::jit_pixel::Code>; 2], pub bank: Box<crate::jit_pixel::Bank> }

pub struct Style {
    /// Sans texture ; avec ; ou rectangle dont la texture n'est ni agrandie ni réduite.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pub kits: [std::sync::OnceLock<Kit>; 3],
    /// Par tranche de distances, quand la texture a plusieurs versions.
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    pub lods: std::sync::OnceLock<Vec<Kit>>,
    pub cycles: u8,
    pub copy: bool,
    pub mix: [Mix; 2],
    /// Couleurs fixes, déjà réparties dans leurs cases.
    pub fixed: [i32; REGS],
    pub fog: [i32; 4],
    pub blend: [i32; 4],
    /// Transparence : quatre choix pour chacun des deux passages.
    pub blender: [[u8; 4]; 2],
    pub force: bool,
    pub alpha_test: u8,
    pub alpha_cvg: bool,
    pub cvg_alpha: bool,
    pub z_cmp: bool,
    pub z_set: bool,
    pub z_mode: u8,
    pub z_prim: Option<(i32, i32)>,
    pub uses: Uses,
    pub persp: bool,
    pub filter: u8,
    pub lod: bool,
    pub detail: bool,
    pub sharpen: bool,
    pub min_level: i32,
    pub tile: usize,
    pub levels: usize,
    pub tex: Vec<Option<Tex>>,
    pub convert: [i32; 4],
    pub color: Arc<Target>,
    pub depth: Option<Arc<Target>>,
    /// Bornes du dessin, en quarts de pixel : gauche, haut, droite, bas ; et une ligne sur deux.
    pub clip: [i32; 4],
    pub field: Option<u32>,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Uses { pub tex0: bool, pub tex1: bool, pub shade: bool, pub noise: bool, pub memory: bool }

/// Valeurs qui varient avec la position : rouge, vert, bleu, opacité, s, t, w, profondeur.
#[derive(Clone, Copy, Default)]
pub struct Plane { pub at: f64, pub dx: f64, pub dy: f64 }

pub struct Shape {
    pub planes: [Plane; 8],
    pub textured: bool,
    /// Rectangle dont la texture n'est ni agrandie ni réduite : pas de demi-texel à inventer.
    pub exact: bool,
    pub dz: i32,
}

/// Dessine les pixels `x0..x1` de la ligne `y`, dans l'image d'origine ou dans la copie fine.
#[inline(always)]
pub fn span<const FINE: bool>(st: &Style, sh: &Shape, reg: &mut [L; REGS], ram: &Ram, y: i32, x0: i32, x1: i32, seed: u32) {
    let c = &*st.color;
    let s = if FINE { c.scale as i32 } else { 1 };
    let inv = 1.0 / s as f64;
    let fy = y as f64 * inv;
    let texy = if sh.exact { fy.floor() } else { fy };
    let start: [(f32, f32); 8] = std::array::from_fn(|k| {
        let p = &sh.planes[k];
        let fy = if k == 4 || k == 5 { texy } else { fy };
        ((p.at + p.dy * fy) as f32, (p.dx * inv) as f32)
    });
    let row = y * c.pitch as i32 * s;
    let zrow = st.depth.as_ref().map(|z| y * z.pitch as i32 * s);
    let mut x = x0;
    #[cfg(all(target_arch = "aarch64", target_os = "android"))]
    if (y as u32) < c.rows * s as u32 && st.depth.as_ref().is_none_or(|z| (y as u32) < z.rows * s as u32) {
        if sh.textured && st.lod { while x < x1 && let Some(kits) = st.lods.get() {
            // La tranche de distances d'abord ; un groupe à cheval sur deux passe par la voie ordinaire.
            let live = (x1 - x).min(N as i32) as usize;
            if let Some(k) = slice::<FINE>(st, sh, &start, x, s, live) && let Some(k) = kits.get(k) && let Some(code) = k.codes[FINE as usize] {
                let to = tailored::<FINE>(st, sh, ram, &start, k, code, y, x, x1, s);
                if to > x { x = to; continue }
            }
            chunk::<FINE>(st, sh, reg, ram, &start, x, y, row, zrow, lanes!(|n| -((n < live) as i32)), s, seed);
            x += N as i32;
        } } else if let Some(k) = st.kits[sh.textured as usize + (sh.textured && sh.exact) as usize].get() && let Some(code) = k.codes[FINE as usize] {
            x = tailored::<FINE>(st, sh, ram, &start, k, code, y, x0, x1, s);
        }
    }
    while x < x1 {
        let live = lanes!(|n| -((x + (n as i32) < x1) as i32));
        chunk::<FINE>(st, sh, reg, ram, &start, x, y, row, zrow, live, s, seed);
        x += N as i32;
    }
}

/// Dans quelle tranche de distances sont les `live` premiers pixels, si c'est la même.
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
#[inline(always)]
fn slice<const FINE: bool>(st: &Style, sh: &Shape, start: &[(f32, f32); 8], x: i32, s: i32, live: usize) -> Option<usize> {
    let fx = flanes!(|n| (x + n as i32) as f32);
    let far = distance(st, sh, start, &fx, if FINE { s as f32 } else { 1.0 }).2;
    let of = |d: i32| if d < 32 { 0 } else { (1 + (31 - (d.min(0x7FFF) >> 5).leading_zeros() as usize)).min(st.levels + 1) };
    let k = of(far[0]);
    far[..live].iter().all(|d| of(*d) == k).then_some(k)
}

/// Confie la ligne au code écrit sur mesure ; rend le premier pixel qu'il a laissé.
#[cfg(all(target_arch = "aarch64", target_os = "android"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn tailored<const FINE: bool>(st: &Style, sh: &Shape, ram: &Ram, start: &[(f32, f32); 8], k: &Kit, code: crate::jit_pixel::Code, y: i32, x0: i32, x1: i32, s: i32) -> i32 {
    let c = &*st.color;
    let limit = c.pitch as i32 * s;
    // En mémoire, les pixels vont par paires échangées : on part d'une paire entière.
    let from = if FINE { x0 } else { x0 & !1 };
    if x0 < 0 || x1 <= x0 || from + N as i32 > limit { return x0 }
    const SMALL: f32 = 1.0 / 65536.0;
    let uv = if st.persp { 1.0 } else { SMALL };
    let scale = [SMALL, SMALL, SMALL, SMALL, uv, uv, 1.0, 1.0 / 8192.0];
    let dz = st.z_prim.map_or(sh.dz, |z| z.1);
    let at = |t: &Target| -> (*mut u8, *mut u8) {
        let i = (y * t.pitch as i32 * s + from) as usize;
        // SAFETY : la ligne est dans l'image, vérifié par `span`, et l'image dans la mémoire, vérifié par `Pens::find`.
        unsafe { if FINE { (t.fine.start().cast_mut().add(i * 4), std::ptr::null_mut()) } else { (ram.0.start().cast_mut().add(t.addr as usize + i * 2), t.seen.start().cast_mut().add(i * 4)) } }
    };
    let (color, seen) = at(c);
    let (depth, zseen) = st.depth.as_ref().map_or((std::ptr::null_mut(), std::ptr::null_mut()), |z| at(z));
    let tex = |yes: bool, k: usize| if yes && sh.textured { st.tex[(st.tile + k) & 7].as_ref().map_or(std::ptr::null(), |t| t.data.as_ptr()) } else { std::ptr::null() };
    let near = if st.lod && sh.textured {
        let step = if FINE { s as f32 } else { 1.0 };
        std::array::from_fn(|i| {
            let (k, (mx, my)) = (4 + i % 3, if i < 3 { (step, 0.0) } else { (0.0, 1.0) });
            let (a, d) = start[k];
            [(a + d * mx + sh.planes[k].dy as f32 * my) * scale[k], d * scale[k], 0.0, 0.0]
        })
    } else { [[0.0; 4]; 6] };
    let mut r = crate::jit_pixel::Row {
        start: std::array::from_fn(|k| [start[k].0 * scale[k], start[k].1 * scale[k], 0.0, 0.0]), room: [[0; 4]; 4], near, bank: k.bank.as_ptr(), color, depth, seen: [seen, zseen],
        tex: [tex(st.uses.tex0, k.tiles[0]), tex(st.uses.tex1, k.tiles[1])], x: from as i64, from: x0 as i64, to: x1 as i64, limit: limit as i64, dz: [dz; 4],
        step: [1.0 / s as f32, 0.001, f32::from_bits(s as u32), 0.0],
    };
    crate::jit_pixel::fresh();
    // SAFETY : les groupes de huit pixels restent dans la ligne, qui n'appartient qu'à ce fil.
    unsafe { code(&mut r) }
    r.x as i32
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn chunk<const FINE: bool>(st: &Style, sh: &Shape, reg: &mut [L; REGS], ram: &Ram, start: &[(f32, f32); 8], x: i32, y: i32, row: i32, zrow: Option<i32>, mut live: L, s: i32, seed: u32) {
    let fx = flanes!(|n| (x + n as i32) as f32);
    let line = |k: usize| { let (a, d) = start[k]; flanes!(|n| a + d * fx[n]) };

    // --- Relief ---
    let (mut z, mut dz) = ([0; N], sh.dz);
    let mut old_z = [0; N];
    if st.z_cmp || st.z_set {
        z = match st.z_prim { Some((v, d)) => { dz = d; [v; N] } None => { let v = line(7); lanes!(|n| ((v[n] * (1.0 / 8192.0)) as i32).clamp(0, 0x3FFFF)) } };
        if let (true, Some(t), Some(r)) = (st.z_cmp, st.depth.as_ref(), zrow) {
            let mut near = [0; N];
            for n in 0..N {
                let i = (r + x + n as i32) as u32;
                let (v, d) = if FINE { let v = t.fine.get32(i as usize * 4); ((v >> 4) as i32, v & 15) } else { let v = t.raw(ram, i); (unpack_z(v as i32), (v & 3) << 2) };
                old_z[n] = v;
                near[n] = d as i32;
            }
            if st.z_mode == 3 { let tol = lanes!(|n| (8 << dz.max(near[n])).max(64)); for n in 0..N { live[n] &= -(((z[n] - old_z[n]).abs() <= tol[n] && old_z[n] != 0x3FFFF) as i32) } }
            else { for n in 0..N { live[n] &= -((z[n] < old_z[n] || old_z[n] == 0x3FFFF) as i32) } }
            if live == [0; N] { return }
        }
    }

    // --- Ingrédients ---
    for k in 0..4 { reg[k] = [0; N] }
    if st.uses.shade { for k in 0..4 { let v = line(k); reg[SHADE as usize + k] = lanes!(|n| ((v[n] * (1.0 / 65536.0)) as i32).clamp(0, 255)) } }
    if st.uses.noise {
        let mut r = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed;
        for n in 0..N { r ^= r << 13; r ^= r >> 17; r ^= r << 5; reg[NOISE as usize][n] = (r >> 24) as i32 }
    }
    if sh.textured && (st.uses.tex0 || st.uses.tex1) { texels::<FINE>(st, sh, reg, start, &fx, s) }

    // --- Mélange ---
    let out = if st.copy {
        [reg[4], reg[5], reg[6], reg[7]]
    } else {
        let mut out = [[0; N]; 4];
        for pass in 2 - st.cycles as usize..2 {
            for (k, m) in st.mix[pass].iter().enumerate() {
                let [a, b, c, d] = m.map(|i| i as usize);
                let mut v = if a == b || c == ZERO as usize { reg[d] } else {
                    let (a, b, c, d) = (&reg[a], &reg[b], &reg[c], &reg[d]);
                    lanes!(|n| ((a[n] - b[n]) * c[n] + (d[n] << 8) + 0x80) >> 8)
                };
                for n in 0..N { v[n] = ((v[n] + 0x80) & 0x1FF) - 0x80 }
                out[k] = v;
            }
            for k in 0..4 { reg[k] = out[k] }
        }
        for v in &mut out { for n in 0..N { v[n] = v[n].clamp(0, 255) } }
        out
    };
    let mut alpha = out[3];
    if st.cvg_alpha {
        // La copie fine n'adoucit pas les bords : elle coupe au milieu de la transparence.
        let least = if FINE && !st.force { 96 } else { 32 };
        for n in 0..N { live[n] &= -((alpha[n] >= least) as i32) }
    }
    if st.alpha_cvg && !st.cvg_alpha { alpha = [255; N] }
    match st.alpha_test {
        1 => { let least = if st.copy { 128 } else { st.blend[3] }; for n in 0..N { live[n] &= -((alpha[n] >= least) as i32) } }
        2 => for n in 0..N { live[n] &= -((alpha[n] >= reg[NOISE as usize][n]) as i32) },
        _ => {}
    }
    if live == [0; N] { return }

    // --- Transparence ---
    let c = &*st.color;
    let at = |n: usize| (row + x + n as i32) as u32;
    let mut px = [out[0], out[1], out[2]];
    if !st.copy {
        let mut mem = [[0; N]; 3];
        if st.uses.memory {
            let v: [u32; N] = std::array::from_fn(|n| if FINE { c.fine.get32(at(n) as usize * 4) } else { full(c.raw(ram, at(n)), c.bytes) });
            mem = [lanes!(|n| (v[n] & 255) as i32), lanes!(|n| (v[n] >> 8 & 255) as i32), lanes!(|n| (v[n] >> 16 & 255) as i32)];
        }
        let shade = reg[SHADE as usize + 3];
        for pass in 0..st.cycles as usize {
            let [p, a, m, b] = st.blender[pass];
            let last = pass + 1 == st.cycles as usize;
            let pick = |i: u8, k: usize| match i { 0 => px[k], 1 => mem[k], 2 => [st.blend[k]; N], _ => [st.fog[k]; N] };
            if last && !st.force { px = [pick(p, 0), pick(p, 1), pick(p, 2)]; break }
            let a = match a { 0 => alpha, 1 => [st.fog[3]; N], 2 => shade, _ => [0; N] };
            if FINE {
                let a = lanes!(|n| a[n] + (a[n] >> 7));
                let b = match b { 0 => lanes!(|n| 256 - a[n]), 1 | 2 => [256; N], _ => [0; N] };
                px = std::array::from_fn(|k| { let (p, m) = (pick(p, k), pick(m, k)); lanes!(|n| ((p[n] * a[n] + m[n] * b[n]) >> 8).min(255)) });
            } else {
                let a = lanes!(|n| a[n] >> 3);
                let b = match b { 0 => lanes!(|n| 32 - a[n]), 1 | 2 => [32; N], _ => [1; N] };
                px = std::array::from_fn(|k| { let (p, m) = (pick(p, k), pick(m, k)); lanes!(|n| ((p[n] * a[n] + m[n] * b[n]) >> 5).min(255)) });
            }
        }
    }

    // --- Écriture ---
    for n in 0..N {
        if live[n] == 0 { continue }
        let i = at(n);
        let (r, g, b) = (px[0][n] as u32 & 255, px[1][n] as u32 & 255, px[2][n] as u32 & 255);
        if FINE { c.fine.set32(i as usize * 4, 0xFF00_0000 | b << 16 | g << 8 | r) }
        else {
            let v = match c.bytes { 1 => r, 2 => r >> 3 << 11 | g >> 3 << 6 | b >> 3 << 1 | 1, _ => r << 24 | g << 16 | b << 8 | 0xE0 };
            store(c, ram, i, v);
        }
        if st.z_set && let (Some(t), Some(r)) = (st.depth.as_ref(), zrow) {
            let i = (r + x + n as i32) as u32;
            if FINE { t.fine.set32(i as usize * 4, (z[n] << 4 | dz) as u32) } else { store(t, ram, i, pack_z(z[n], dz)) }
        }
    }
}

/// Écrit dans l'image d'origine, et retient que c'est bien la console qui l'a fait.
#[inline(always)]
pub fn store(t: &Target, ram: &Ram, i: u32, v: u32) {
    let a = t.addr + i * t.bytes;
    match t.bytes { 1 => ram.w8(a, v as u8), 2 => ram.w16(a, v as u16), _ => ram.w32(a, v) }
    if t.scale > 0 && i < t.pitch * t.rows { t.seen.set32(i as usize * 4, !v) }
}

/// Place des pixels dans la texture, en 32es de texel, décalée d'autant de pixels.
#[inline(always)]
fn place(st: &Style, sh: &Shape, start: &[(f32, f32); 8], tx: &[f32; N], mx: f32, my: f32) -> (L, L) {
    let at = |k: usize| { let (a, d) = start[k]; let a = a + d * mx + sh.planes[k].dy as f32 * my; flanes!(|n| a + d * tx[n]) };
    let (u, v) = (at(4), at(5));
    if st.persp {
        let w = at(6);
        let k = flanes!(|n| 32768.0 / w[n].max(1.0));
        (lanes!(|n| ((u[n] * k[n]) as i32).clamp(-65536, 65535)), lanes!(|n| ((v[n] * k[n]) as i32).clamp(-65536, 65535)))
    } else {
        (lanes!(|n| (u[n] * (1.0 / 65536.0)).floor() as i32), lanes!(|n| (v[n] * (1.0 / 65536.0)).floor() as i32))
    }
}
/// Place, et chemin parcouru dans la texture d'un pixel au suivant : plus il est long, plus la surface est loin.
#[inline(always)]
fn distance(st: &Style, sh: &Shape, start: &[(f32, f32); 8], tx: &[f32; N], step: f32) -> (L, L, L) {
    let ((u, v), (ux, vx), (uy, vy)) = (place(st, sh, start, tx, 0.0, 0.0), place(st, sh, start, tx, step, 0.0), place(st, sh, start, tx, 0.0, 1.0));
    (u, v, lanes!(|n| (ux[n] - u[n]).abs().max((vx[n] - v[n]).abs()).max((uy[n] - u[n]).abs()).max((vy[n] - v[n]).abs())))
}

#[inline(always)]
fn texels<const FINE: bool>(st: &Style, sh: &Shape, reg: &mut [L; REGS], start: &[(f32, f32); 8], fx: &[f32; N], s: i32) {
    let tx = if sh.exact && FINE { let i = 1.0 / s as f32; flanes!(|n| ((fx[n] * i + 0.001) as i32 * s) as f32) } else { *fx };
    let filter = if st.copy { 0 } else { st.filter };
    let put = |reg: &mut [L; REGS], to: u8, c: [L; 4]| for k in 0..4 { reg[to as usize + k] = c[k] };
    if !st.lod {
        let (u, v) = place(st, sh, start, &tx, 0.0, 0.0);
        for (yes, to, k) in [(st.uses.tex0, TEX0, st.tile), (st.uses.tex1, TEX1, (st.tile + 1) & 7)] {
            if let (true, Some(t)) = (yes, &st.tex[k]) {
                let mut c = t.sample(&u, &v, filter);
                if t.yuv { video(st, &mut c) }
                put(reg, to, c);
            }
        }
        return;
    }
    // Plus la surface est loin, plus on prend une petite version de la texture.
    let (u, v, far) = distance(st, sh, start, &tx, if FINE { s as f32 } else { 1.0 });
    let (mut a, mut b) = ([0usize; N], [0usize; N]);
    let top = st.levels as i32;
    for n in 0..N {
        let d = far[n].min(0x7FFF);
        let near = d < 32;
        let l = d.max(st.min_level).max(if st.sharpen || st.detail { 0 } else { 32 });
        let level = if l < 32 { 0 } else { 31 - (l >> 5).leading_zeros() as i32 };
        let last = level >= top;
        let mut frac = if near && l < 32 { if st.sharpen { (l << 3) - 256 } else if st.detail { l << 3 } else { 0 } } else { (l << 3 >> level) & 255 };
        if last && !(near && (st.sharpen || st.detail)) { frac = 255 }
        reg[LOD as usize][n] = frac;
        let lv = level.min(top);
        let (i, j) = if st.detail { if near { (0, 1) } else { ((lv + 1).min(top + 1), (lv + 2).min(top + 1)) } } else { (lv, if near && !st.sharpen { lv } else { (lv + 1).min(top) }) };
        a[n] = (st.tile + i as usize) & 7;
        b[n] = (st.tile + j as usize) & 7;
    }
    for (yes, to, which) in [(st.uses.tex0, TEX0, &a), (st.uses.tex1, TEX1, &b)] {
        if !yes { continue }
        // Presque toujours, les huit pixels voisins prennent la même.
        if which.iter().all(|k| *k == which[0]) {
            if let Some(t) = &st.tex[which[0]] { put(reg, to, t.sample(&u, &v, filter)) }
        } else {
            for n in 0..N {
                let Some(t) = &st.tex[which[n]] else { for k in 0..4 { reg[to as usize + k][n] = 0 } continue };
                let c = t.sample(&[u[n]; N], &[v[n]; N], filter);
                for k in 0..4 { reg[to as usize + k][n] = c[k][0] }
            }
        }
    }
}

/// Couleurs vidéo vers rouge, vert, bleu.
fn video(st: &Style, c: &mut [L; 4]) {
    let [k0, k1, k2, k3] = st.convert;
    for n in 0..N {
        let (u, v, y) = (c[0][n] - 128, c[1][n] - 128, c[2][n]);
        c[0][n] = y + ((k0 * v + 128) >> 8);
        c[1][n] = y + ((k1 * u + k2 * v + 128) >> 8);
        c[2][n] = y + ((k3 * u + 128) >> 8);
        c[3][n] = y;
    }
}
