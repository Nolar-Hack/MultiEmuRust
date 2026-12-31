//! Le calcul vectoriel : 128 nombres vus comme huit matrices de 4 x 4, lues en ligne, en colonne ou d'un bloc.

use crate::cpu::Regs;
use crate::mem::Mem;
use std::f32::consts::*;

type V = [f32; 4];

pub fn cells(r: u32, n: usize) -> [usize; 4] {
    let (m, c) = ((r >> 2 & 7) as usize * 4, (r & 3) as usize);
    let across = r >> 5 & 1 != 0 && n > 1;
    let row = match n { 1 => r >> 5 & 3, 3 => r >> 6 & 1, _ => r >> 5 & 2 } as usize;
    std::array::from_fn(|i| if across { m + (row + i & 3) + c * 32 } else { m + c + (row + i & 3) * 32 })
}
/// Case de la colonne `a`, élément `b` d'une matrice.
pub fn cell(r: u32, n: usize, a: usize, b: usize) -> usize {
    let (m, c) = ((r >> 2 & 7) as usize * 4, (r & 3) as usize);
    let row = if n == 3 { r >> 6 & 1 } else { r >> 5 & 2 } as usize;
    if r >> 5 & 1 != 0 { m + (row + b & 3) + (c + a & 3) * 32 } else { m + (c + a & 3) + (row + b & 3) * 32 }
}

fn turn_sin(x: f32) -> f32 {
    let q = x.rem_euclid(4.0);
    match q { 0.0 => 0.0, 1.0 => 1.0, 2.0 => 0.0, 3.0 => -1.0, _ => (q as f64 * std::f64::consts::FRAC_PI_2).sin() as f32 }
}
fn turn_cos(x: f32) -> f32 { turn_sin(x + 1.0) }

pub fn half(h: u32) -> f32 {
    let (s, e, f) = (h >> 15 & 1, h >> 10 & 31, h & 0x3FF);
    let v = match e { 0 => f as f32 * 2f32.powi(-24), 31 => if f == 0 { f32::INFINITY } else { f32::NAN }, _ => f32::from_bits((e + 112) << 23 | f << 13) };
    if s != 0 { -v } else { v }
}
fn to_half(v: f32) -> u32 {
    let (b, s) = (v.to_bits(), if v.is_sign_negative() { 0x8000 } else { 0 });
    let e = (b >> 23 & 255) as i32 - 112;
    s | if v.is_nan() { 0x7C01 } else if e >= 31 { 0x7C00 } else if e <= 0 { if e < -10 { 0 } else { (b & 0x7F_FFFF | 0x80_0000) >> (14 - e) } } else { (e as u32) << 10 | b >> 13 & 0x3FF }
}

static CONST: [f32; 32] = [0.0, f32::MAX, SQRT_2, FRAC_1_SQRT_2, FRAC_2_SQRT_PI, FRAC_2_PI, FRAC_1_PI, FRAC_PI_4, FRAC_PI_2, PI, E, LOG2_E, LOG10_E, LN_2, LN_10, TAU, FRAC_PI_6, LOG10_2, LOG2_10, 0.866_025_4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// Constantes que désigne un préfixe.
pub static CASES: [f32; 8] = [0.0, 1.0, 2.0, 0.5, 3.0, 1.0 / 3.0, 0.25, 1.0 / 6.0];

impl Regs {
    fn raw(&self, r: u32, n: usize) -> V { let c = cells(r, n); std::array::from_fn(|i| if i < n { self.v[c[i]] } else { 0.0 }) }
    fn src(&self, r: u32, n: usize, p: u32) -> V {
        let v = self.raw(r, n);
        if p == 0xE4 { return v }
        std::array::from_fn(|i| {
            let (k, abs) = ((p >> (i * 2) & 3) as usize, p >> (8 + i) & 1 != 0);
            let x = if p >> (12 + i) & 1 != 0 { CASES[k + abs as usize * 4] } else if abs { v[k].abs() } else { v[k] };
            if p >> (16 + i) & 1 != 0 { -x } else { x }
        })
    }
    fn put(&mut self, r: u32, n: usize, v: V) {
        let (c, p) = (cells(r, n), self.vc[2]);
        for i in 0..n {
            if p >> (8 + i) & 1 != 0 { continue }
            self.v[c[i]] = match p >> (i * 2) & 3 { 1 => v[i].clamp(0.0, 1.0), 3 => v[i].clamp(-1.0, 1.0), _ => v[i] };
        }
    }
    fn matrix(&self, r: u32, n: usize) -> [V; 4] { std::array::from_fn(|a| std::array::from_fn(|b| if a < n && b < n { self.v[cell(r, n, a, b)] } else { 0.0 })) }
    fn put_matrix(&mut self, r: u32, n: usize, m: [V; 4]) { for a in 0..n { for b in 0..n { self.v[cell(r, n, a, b)] = m[a][b] } } }

    /// Faux si l'instruction n'existe pas.
    pub fn vector(&mut self, m: &Mem, op: u32, pc: u32) -> bool {
        let (rs, rt) = ((op >> 21 & 31) as usize, (op >> 16 & 31) as usize);
        let ea = self.r[rs].wrapping_add((op & 0xFFFC) as i16 as i32 as u32);
        let n = (op >> 7 & 1 | op >> 14 & 2) as usize + 1;
        let (vd, vs, vt) = (op & 127, op >> 8 & 127, op >> 16 & 127);
        let one = |r: u32| cells(r, 1)[0];
        let quad = op >> 16 & 31 | (op & 1) << 5;
        match op >> 26 {
            0x32 => { self.v[one(op >> 16 & 31 | (op & 3) << 5)] = m.rf(ea); return true }
            0x3A => { m.w32(ea, self.v[one(op >> 16 & 31 | (op & 3) << 5)].to_bits()); return true }
            0x36 => { for (i, c) in cells(quad, 4).into_iter().enumerate() { self.v[c] = m.rf(ea + i as u32 * 4) } return true }
            0x3E => { for (i, c) in cells(quad, 4).into_iter().enumerate() { m.w32(ea + i as u32 * 4, self.v[c].to_bits()) } return true }
            k @ (0x35 | 0x3D) => {
                let (c, at) = (cells(quad, 4), (ea >> 2 & 3) as usize);
                let pairs: Vec<(usize, u32)> = if op & 2 == 0 { (0..=at).map(|i| (c[3 - i], ea.wrapping_sub(i as u32 * 4))).collect() } else { (0..4 - at).map(|i| (c[i], ea + i as u32 * 4)).collect() };
                for (c, a) in pairs { if k == 0x35 { self.v[c] = m.rf(a) } else { m.w32(a, self.v[c].to_bits()) } }
                return true;
            }
            0x12 => {
                let k = (op & 255) as usize;
                match rs {
                    3 => { self.r[rt] = if k < 128 { self.v[one(k as u32)].to_bits() } else { self.vc[k & 15] }; self.r[0] = 0 }
                    7 => if k < 128 { self.v[one(k as u32)] = f32::from_bits(self.r[rt]) } else { self.vc[k & 15] = self.r[rt] },
                    8 => {
                        let yes = (self.vc[3] >> (op >> 18 & 7) & 1 != 0) == (op >> 16 & 1 != 0);
                        if yes { self.npc = pc.wrapping_add(4).wrapping_add((op as i16 as i32 as u32) << 2) } else if op >> 17 & 1 != 0 { self.jump(pc.wrapping_add(8)) }
                    }
                    _ => return false,
                }
                return true;
            }
            0x37 => {
                match op >> 24 & 3 {
                    3 => { let v = if op >> 23 & 1 == 0 { op as i16 as f32 } else { half(op & 0xFFFF) }; self.put(vt, 1, [v; 4]) }
                    k => { self.vc[k as usize] = op & 0xF_FFFF; return true }
                }
            }
            0x3F => return true,
            0x18 | 0x19 | 0x1B => {
                let (k, ps, pt) = (op >> 23 & 7, self.vc[0], self.vc[1]);
                let s = self.src(vs, n, ps);
                let tn = if (op >> 26, k) == (0x19, 2) { 1 } else { n };
                let t = self.src(vt, tn, pt);
                let each = |f: fn(f32, f32) -> f32| -> V { std::array::from_fn(|i| f(s[i], t[i])) };
                match (op >> 26, k) {
                    (0x18, 0) => self.put(vd, n, each(|a, b| a + b)),
                    (0x18, 1) => self.put(vd, n, each(|a, b| a - b)),
                    (0x18, 2) => self.put(vd, n, each(|a, b| a * 2f32.powi(b.to_bits() as i32))),
                    (0x18, 7) => self.put(vd, n, each(|a, b| a / b)),
                    (0x19, 0) => self.put(vd, n, each(|a, b| a * b)),
                    (0x19, 1) => self.put(vd, 1, [(0..n).map(|i| s[i] * t[i]).sum(); 4]),
                    (0x19, 2) => self.put(vd, n, s.map(|a| a * t[0])),
                    (0x19, 4) => self.put(vd, 1, [(0..n).map(|i| if i == n - 1 { t[i] } else { s[i] * t[i] }).sum(); 4]),
                    (0x19, 5) => self.put(vd, 3, [s[1] * t[2], s[2] * t[0], s[0] * t[1], 0.0]),
                    (0x19, 6) => self.put(vd, 1, [s[0] * t[1] - s[1] * t[0]; 4]),
                    (0x1B, 0) => {
                        let (mut cc, mut any, mut all) = (0, false, true);
                        for i in 0..n {
                            let (a, b) = (s[i], t[i]);
                            let c = match op & 15 {
                                0 => false, 1 => a == b, 2 => a < b, 3 => a <= b, 4 => true, 5 => a != b, 6 => a >= b, 7 => a > b,
                                8 => a == 0.0, 9 => a.is_nan(), 10 => a.is_infinite(), 11 => !a.is_finite(), 12 => a != 0.0, 13 => !a.is_nan(), 14 => !a.is_infinite(), _ => a.is_finite(),
                            };
                            cc |= (c as u32) << i;
                            any |= c;
                            all &= c;
                        }
                        let touched = (1 << n) - 1 | 0x30;
                        self.vc[3] = self.vc[3] & !touched | cc | (any as u32) << 4 | (all as u32) << 5;
                    }
                    (0x1B, 2) => self.put(vd, n, each(f32::min)),
                    (0x1B, 3) => self.put(vd, n, each(f32::max)),
                    (0x1B, 5) => self.put(vd, n, each(|a, b| if a > b { 1.0 } else if a < b { -1.0 } else { 0.0 })),
                    (0x1B, 6) => self.put(vd, n, each(|a, b| (a >= b) as u32 as f32)),
                    (0x1B, 7) => self.put(vd, n, each(|a, b| (a < b) as u32 as f32)),
                    _ => return false,
                }
            }
            0x34 => if !self.single(op, n, vd, vs, vt) { return false },
            0x3C => {
                let k = op >> 23 & 7;
                match k {
                    0 => {
                        let (s, t) = (self.matrix(vs, n), self.matrix(vt, n));
                        self.put_matrix(vd, n, std::array::from_fn(|a| std::array::from_fn(|b| (0..n).map(|c| s[b][c] * t[a][c]).sum())));
                    }
                    1..=3 => {
                        let side = k as usize + 1;
                        let (s, t) = (self.matrix(vs, side), self.raw(vt, n));
                        let v = std::array::from_fn(|i| (0..n.min(side)).map(|c| s[i][c] * t[c]).sum::<f32>() + if n < side { s[i][side - 1] } else { 0.0 });
                        self.put(vd, side, v);
                    }
                    4 => { let (s, t) = (self.matrix(vs, n), self.v[one(vt)]); self.put_matrix(vd, n, s.map(|c| c.map(|x| x * t))) }
                    5 => {
                        let (s, t) = (self.raw(vs, n), self.raw(vt, n));
                        self.put(vd, n, if n == 3 { [s[1] * t[2] - s[2] * t[1], s[2] * t[0] - s[0] * t[2], s[0] * t[1] - s[1] * t[0], 0.0] } else {
                            [s[0] * t[3] + s[1] * t[2] - s[2] * t[1] + s[3] * t[0], -s[0] * t[2] + s[1] * t[3] + s[2] * t[0] + s[3] * t[1],
                             s[0] * t[1] - s[1] * t[0] + s[2] * t[3] + s[3] * t[2], -s[0] * t[0] - s[1] * t[1] - s[2] * t[2] + s[3] * t[3]]
                        });
                    }
                    7 if op >> 21 & 1 == 0 => {
                        let v = match op >> 16 & 15 {
                            0 => self.matrix(vs, n),
                            3 => std::array::from_fn(|a| std::array::from_fn(|b| (a == b) as u32 as f32)),
                            6 => [[0.0; 4]; 4],
                            7 => [[1.0; 4]; 4],
                            _ => return false,
                        };
                        self.put_matrix(vd, n, v);
                    }
                    7 => {
                        let (x, k) = (self.v[one(vs)], op >> 16 & 31);
                        let (sin, cos) = (turn_sin(x) * if k & 16 != 0 { -1.0 } else { 1.0 }, turn_cos(x));
                        let (a, b) = ((k >> 2 & 3) as usize, (k & 3) as usize);
                        let mut v = if a == b { [sin; 4] } else { [0.0; 4] };
                        v[a] = sin;
                        v[b] = cos;
                        self.put(vd, n, v);
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
        // Un préfixe ne sert qu'à l'instruction qui le suit.
        (self.vc[0], self.vc[1], self.vc[2]) = (0xE4, 0xE4, 0);
        true
    }

    fn single(&mut self, op: u32, n: usize, vd: u32, vs: u32, vt: u32) -> bool {
        let (s, k) = (self.src(vs, n, self.vc[0]), op >> 16 & 31);
        let bits = s.map(f32::to_bits);
        let of = |v: [u32; 4]| v.map(f32::from_bits);
        match op >> 21 & 31 {
            0 => {
                let v: V = match k {
                    0 => s,
                    1 => s.map(f32::abs),
                    2 => s.map(|x| -x),
                    3 => std::array::from_fn(|i| (i == vd as usize & if n == 2 { 1 } else { 3 }) as u32 as f32),
                    4 => s.map(|x| x.clamp(0.0, 1.0)),
                    5 => s.map(|x| x.clamp(-1.0, 1.0)),
                    6 => [0.0; 4],
                    7 => [1.0; 4],
                    16 => s.map(|x| 1.0 / x),
                    17 => s.map(|x| 1.0 / x.sqrt()),
                    18 => s.map(turn_sin),
                    19 => s.map(turn_cos),
                    20 => s.map(f32::exp2),
                    21 => s.map(f32::log2),
                    22 => s.map(|x| x.abs().sqrt()),
                    23 => s.map(|x| x.clamp(-1.0, 1.0).asin() * FRAC_2_PI),
                    24 => s.map(|x| -1.0 / x),
                    26 => s.map(|x| -turn_sin(x)),
                    28 => s.map(|x| (-x).exp2()),
                    _ => return false,
                };
                self.put(vd, n, v);
            }
            1 => match k {
                0 => self.vc[8] = bits[0],
                1..=3 => {
                    let v = std::array::from_fn(|_| {
                        self.vc[8] = self.vc[8].wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
                        let r = self.vc[8].rotate_left(13) ^ self.vc[8];
                        f32::from_bits(match k { 1 => r, 2 => 0x3F80_0000 | r & 0x7F_FFFF, _ => 0x4000_0000 | r & 0x7F_FFFF })
                    });
                    self.put(vd, n, v);
                }
                18 => { let v = of([to_half(s[0]) | to_half(s[1]) << 16, to_half(s[2]) | to_half(s[3]) << 16, 0, 0]); self.put(vd, n.div_ceil(2), v) }
                19 => self.put(vd, (n * 2).min(4), [half(bits[0] & 0xFFFF), half(bits[0] >> 16), half(bits[1] & 0xFFFF), half(bits[1] >> 16)]),
                22 => self.put(vd, n, bits.map(|b| f32::from_bits(b & 0x807F_FFFF | 0x3F80_0000))),
                23 => self.put(vd, n, bits.map(|b| (b >> 23 & 255) as f32 - 127.0)),
                24 => self.put(vd, 4, of(std::array::from_fn(|i| (bits[0] >> (i * 8) & 255) * 0x101_0101 >> 1))),
                25 => self.put(vd, 4, of(std::array::from_fn(|i| (bits[0] >> (i * 8) & 255) << 24))),
                26 | 27 => { let d = (k == 26) as u32; self.put(vd, (n * 2).min(4), of(std::array::from_fn(|i| (bits[i / 2] >> (i % 2 * 16)) << 16 >> d))) }
                28 => self.put(vd, 1, of([(0..4).fold(0, |a, i| a | (if (bits[i] as i32) < 0 { 0 } else { bits[i] >> 23 }) << (i * 8)); 4])),
                29 => self.put(vd, 1, of([(0..4).fold(0, |a, i| a | bits[i] >> 24 << (i * 8)); 4])),
                30 => { let h = |i: usize| if (bits[i] as i32) < 0 { 0 } else { bits[i] >> 15 }; self.put(vd, n.div_ceil(2), of([h(0) | h(1) << 16, h(2) | h(3) << 16, 0, 0])) }
                31 => { let h = |i: usize| bits[i] >> 16; self.put(vd, n.div_ceil(2), of([h(0) | h(1) << 16, h(2) | h(3) << 16, 0, 0])) }
                _ => return false,
            },
            2 => {
                let [x, y, z, w] = s;
                let (v, n) = match k {
                    0 => ([x.min(y), x.max(y), z.min(w), z.max(w)], n),
                    1 => ([x.min(w), y.min(z), y.max(z), x.max(w)], n),
                    2 => ([x + y, x - y, z + w, z - w], n),
                    3 => ([x + z, y + w, x - z, y - w], n),
                    4 => (s.map(|a| 1.0 - a), n),
                    5 => ([(1.0 - x).clamp(0.0, 1.0), x.clamp(0.0, 1.0), (1.0 - y).clamp(0.0, 1.0), y.clamp(0.0, 1.0)], (n * 2).min(4)),
                    6 => ([s[..n].iter().sum(); 4], 1),
                    7 => ([s[..n].iter().sum::<f32>() / n as f32; 4], 1),
                    8 => ([x.max(y), x.min(y), z.max(w), z.min(w)], n),
                    9 => ([x.max(w), y.max(z), y.min(z), x.min(w)], n),
                    10 => (s.map(|a| if a > 0.0 { 1.0 } else if a < 0.0 { -1.0 } else { 0.0 }), n),
                    16 => ([f32::from_bits(self.vc[(vs & 15) as usize]); 4], 1),
                    17 => { self.vc[(vd & 15) as usize] = bits[0]; return true }
                    25..=27 => {
                        let c = |i: usize| { let b = bits[i]; match k {
                            25 => b >> 4 & 0xF | b >> 8 & 0xF0 | b >> 12 & 0xF00 | b >> 16 & 0xF000,
                            26 => b >> 3 & 0x1F | b >> 6 & 0x3E0 | b >> 9 & 0x7C00 | b >> 16 & 0x8000,
                            _ => b >> 3 & 0x1F | b >> 5 & 0x7E0 | b >> 8 & 0xF800,
                        } };
                        (of([c(0) | c(1) << 16, c(2) | c(3) << 16, 0, 0]), 2)
                    }
                    _ => return false,
                };
                self.put(vd, n, v);
            }
            3 => self.put(vd, n, [CONST[k as usize]; 4]),
            16..=19 => {
                let (scale, how) = (2f64.powi(k as i32), op >> 21 & 3);
                self.put(vd, n, s.map(|x| {
                    let v = x as f64 * scale;
                    let v = match how { 0 => v.round_ties_even(), 1 => v.trunc(), 2 => v.ceil(), _ => v.floor() };
                    f32::from_bits(if x.is_nan() { i32::MAX } else { v as i32 } as u32)
                }));
            }
            20 => self.put(vd, n, bits.map(|b| (b as i32 as f64 * 2f64.powi(-(k as i32))) as f32)),
            21 => {
                let (want, i3, mut d) = (op >> 19 & 1 == 0, op >> 16 & 7, self.raw(vd, n));
                for i in 0..n { if (self.vc[3] >> (if i3 == 6 { i as u32 } else { i3 }) & 1 != 0) == want { d[i] = s[i] } }
                self.put(vd, n, d);
            }
            24..=31 => {
                let e = (vt | (op >> 23 & 1) << 7) as i32;
                self.put(vd, n, s.map(|x| { let k = 2f32.powi(e - 127); if x.is_finite() && k > 0.0 { x % k } else { x } }));
            }
            _ => return false,
        }
        true
    }
}

#[test]
fn matrices_and_vectors() {
    let (m, mut r) = (Mem::new(), Regs::default());
    // M000 = identité doublée, puis vtfm4 d'une colonne.
    let col = |r: &mut Regs, c: u32, v: V| r.put(c, 4, v);
    for i in 0..4 { let mut v = [0.0; 4]; v[i] = 2.0; v[3] = if i < 3 { 10.0 } else { 1.0 }; col(&mut r, i as u32, v) }
    col(&mut r, 4, [1.0, 2.0, 3.0, 1.0]);
    // vtfm4.q C200, E000, C100
    assert!(r.vector(&m, 0xF180_0000 | 4 << 16 | 0x8000 | (0x20) << 8 | 0x80 | 8, 0));
    assert_eq!(r.raw(8, 4), [2.0, 4.0, 6.0, 61.0]);
    // vadd.t avec un préfixe : le second membre devient la constante 1.
    r.vc[1] = 0xE4 | 7 << 12 & 0xF000 | 0x55 & 0;
    r.vc[1] = 0x55 | 0x7000;
    assert!(r.vector(&m, 0x6000_0000 | 4 << 16 | 0x8000 | 4 << 8 | 12, 0));
    assert_eq!((r.raw(12, 3), r.vc[1]), ([2.0, 3.0, 4.0, 0.0], 0xE4));
    assert_eq!((half(0x3C00), half(0xC000), to_half(1.0), to_half(-2.0)), (1.0, -2.0, 0x3C00, 0xC000));
}
