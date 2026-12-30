//! Coprocesseur de géométrie : tourne et projette les points, calcule les lumières.

use emu_core::persist;

pub struct Gte {
    v: [[i16; 3]; 3],
    rgbc: u32,
    otz: u16,
    ir: [i16; 4],
    sxy: [[i16; 2]; 3],
    sz: [u16; 4],
    rgb: [u32; 3],
    res: u32,
    mac: [i32; 4],
    lzcs: u32,
    /// Rotation, lumières, couleurs des lumières.
    m: [[[i16; 3]; 3]; 3],
    /// Déplacement, fond, couleur au loin.
    t: [[i32; 3]; 3],
    ofs: [i32; 2],
    h: u16,
    dqa: i16,
    dqb: i32,
    zsf: [i16; 2],
    flag: u32,
    /// Garder la position exacte des points projetés, et montrer plus large.
    pub precise: bool,
    pub wide: bool,
    pub points: [(u32, [f32; 3]); 3],
    pub count: usize,
}
persist!(Gte { v, rgbc, otz, ir, sxy, sz, rgb, res, mac, lzcs, m, t, ofs, h, dqa, dqb, zsf, flag });

impl Default for Gte {
    fn default() -> Self {
        Self {
            v: [[0; 3]; 3], rgbc: 0, otz: 0, ir: [0; 4], sxy: [[0; 2]; 3], sz: [0; 4], rgb: [0; 3], res: 0, mac: [0; 4], lzcs: 0,
            m: [[[0; 3]; 3]; 3], t: [[0; 3]; 3], ofs: [0; 2], h: 0, dqa: 0, dqb: 0, zsf: [0; 2], flag: 0,
            precise: false, wide: false, points: [(0, [0.0; 3]); 3], count: 0,
        }
    }
}

/// Inverses approchés, comme la table de la puce.
static UNR: [u8; 257] = {
    let mut t = [0; 257];
    let mut n = 0;
    while n < 256 {
        let v = (0x40000 / (n as i32 + 0x100) + 1) / 2 - 0x101;
        t[n] = if v < 0 { 0 } else { v as u8 };
        n += 1;
    }
    t
};

fn pair(v: u32) -> [i16; 2] {
    [v as i16, (v >> 16) as i16]
}
fn join(a: i16, b: i16) -> u32 {
    a as u16 as u32 | (b as u16 as u32) << 16
}

impl Gte {
    pub fn read(&self, r: u32) -> u32 {
        match r {
            0 | 2 | 4 => { let v = self.v[r as usize / 2]; join(v[0], v[1]) }
            1 | 3 | 5 => self.v[r as usize / 2][2] as i32 as u32,
            6 => self.rgbc,
            7 => self.otz as u32,
            8..=11 => self.ir[r as usize - 8] as i32 as u32,
            12..=15 => { let s = self.sxy[(r as usize - 12).min(2)]; join(s[0], s[1]) }
            16..=19 => self.sz[r as usize - 16] as u32,
            20..=22 => self.rgb[r as usize - 20],
            23 => self.res,
            24..=27 => self.mac[r as usize - 24] as u32,
            28 | 29 => (1..4).fold(0, |c, i| c | ((self.ir[i] >> 7).clamp(0, 31) as u32) << ((i - 1) * 5)),
            30 => self.lzcs,
            31 => if (self.lzcs as i32) < 0 { self.lzcs.leading_ones() } else { self.lzcs.leading_zeros() },
            32.. => {
                let k = r as usize - 32;
                match k {
                    24 | 25 => self.ofs[k - 24] as u32,
                    // La puce relit cette distance avec un signe qu'elle n'a pas.
                    26 => self.h as i16 as i32 as u32,
                    27 => self.dqa as i32 as u32,
                    28 => self.dqb as u32,
                    29 | 30 => self.zsf[k - 29] as i32 as u32,
                    31 => self.flag,
                    _ => {
                        let (g, k) = (k / 8, k % 8);
                        if k >= 5 { self.t[g][k - 5] as u32 }
                        else if k == 4 { self.m[g][2][2] as i32 as u32 }
                        else { let f = |i: usize| self.m[g][i / 3][i % 3]; join(f(k * 2), f(k * 2 + 1)) }
                    }
                }
            }
        }
    }

    pub fn write(&mut self, r: u32, v: u32) {
        match r {
            0 | 2 | 4 => { let [x, y] = pair(v); let p = &mut self.v[r as usize / 2]; (p[0], p[1]) = (x, y) }
            1 | 3 | 5 => self.v[r as usize / 2][2] = v as i16,
            6 => self.rgbc = v,
            7 => self.otz = v as u16,
            8..=11 => self.ir[r as usize - 8] = v as i16,
            12..=14 => self.sxy[r as usize - 12] = pair(v),
            15 => self.push_xy(pair(v)),
            16..=19 => self.sz[r as usize - 16] = v as u16,
            20..=22 => self.rgb[r as usize - 20] = v,
            23 => self.res = v,
            24..=27 => self.mac[r as usize - 24] = v as i32,
            28 => (1..4).for_each(|i| self.ir[i] = ((v >> ((i - 1) * 5) & 31) << 7) as i16),
            30 => self.lzcs = v,
            29 | 31 => {}
            32.. => {
                let k = r as usize - 32;
                match k {
                    24 | 25 => self.ofs[k - 24] = v as i32,
                    26 => self.h = v as u16,
                    27 => self.dqa = v as i16,
                    28 => self.dqb = v as i32,
                    29 | 30 => self.zsf[k - 29] = v as i16,
                    31 => { self.flag = v & 0x7FFF_F000; self.sum_flags() }
                    _ => {
                        let (g, k) = (k / 8, k % 8);
                        if k >= 5 { self.t[g][k - 5] = v as i32 }
                        else if k == 4 { self.m[g][2][2] = v as i16 }
                        else { let [a, b] = pair(v); let i = k * 2; self.m[g][i / 3][i % 3] = a; self.m[g][(i + 1) / 3][(i + 1) % 3] = b }
                    }
                }
            }
        }
    }

    fn sum_flags(&mut self) {
        self.flag = self.flag & 0x7FFF_FFFF | ((self.flag & 0x7F87_E000 != 0) as u32) << 31;
    }
    fn push_xy(&mut self, p: [i16; 2]) {
        self.sxy = [self.sxy[1], self.sxy[2], p];
    }
    fn push_z(&mut self, z: i32) {
        if !(0..=0xFFFF).contains(&z) { self.flag |= 1 << 18 }
        self.sz = [self.sz[1], self.sz[2], self.sz[3], z.clamp(0, 0xFFFF) as u16];
    }
    /// Somme sur 44 bits ; un dépassement se note et se replie.
    #[inline(always)]
    fn long(&mut self, i: usize, v: i64) -> i64 {
        if v > 0x7FF_FFFF_FFFF { self.flag |= 1 << (30 - i) }
        if v < -0x800_0000_0000 { self.flag |= 1 << (27 - i) }
        v << 20 >> 20
    }
    #[inline(always)]
    fn mac0(&mut self, v: i64) -> i64 {
        if v > i32::MAX as i64 { self.flag |= 1 << 16 }
        if v < i32::MIN as i64 { self.flag |= 1 << 15 }
        self.mac[0] = v as i32;
        v
    }
    #[inline(always)]
    fn sat(&mut self, i: usize, v: i32, lm: bool) {
        let low = if lm { 0 } else { -0x8000 };
        if v < low || v > 0x7FFF { self.flag |= 1 << (24 - i) }
        self.ir[i + 1] = v.clamp(low, 0x7FFF) as i16;
    }
    fn sat0(&mut self, v: i64) {
        if !(0..=0x1000).contains(&v) { self.flag |= 1 << 12 }
        self.ir[0] = v.clamp(0, 0x1000) as i16;
    }
    #[inline(always)]
    fn put(&mut self, v: [i64; 3], sf: u32, lm: bool) {
        for i in 0..3 {
            let x = self.long(i, v[i]);
            self.mac[i + 1] = (x >> sf) as i32;
            self.sat(i, self.mac[i + 1], lm);
        }
    }
    /// Matrice par vecteur, plus un déplacement.
    #[inline(always)]
    fn turn(&mut self, m: &[[i16; 3]; 3], v: [i16; 3], t: [i32; 3], sf: u32, lm: bool) {
        let mut out = [0; 3];
        for i in 0..3 {
            let mut x = (t[i] as i64) << 12;
            for k in 0..3 { x = self.long(i, x + m[i][k] as i64 * v[k] as i64) }
            out[i] = x;
        }
        for i in 0..3 {
            self.mac[i + 1] = (out[i] >> sf) as i32;
            self.sat(i, self.mac[i + 1], lm);
        }
    }

    fn divide(&mut self) -> i64 {
        let (h, z) = (self.h as u32, self.sz[3] as u32);
        if h >= z * 2 {
            self.flag |= 1 << 17;
            return 0x1FFFF;
        }
        let k = (z as u16).leading_zeros();
        let (n, d) = ((h as u64) << k, z << k);
        let u = UNR[((d - 0x7FC0) >> 7) as usize] as u32 + 0x101;
        let d = (0x200_0080 - d * u) >> 8;
        let d = (0x80 + d * u) >> 8;
        ((n * d as u64 + 0x8000) >> 16).min(0x1FFFF) as i64
    }

    fn project(&mut self, k: usize, sf: u32, lm: bool, last: bool) {
        let (v, mut deep, mut exact) = (self.v[k], 0, [0i64; 3]);
        for i in 0..3 {
            let mut x = (self.t[0][i] as i64) << 12;
            for k in 0..3 { x = self.long(i, x + self.m[0][i][k] as i64 * v[k] as i64) }
            self.mac[i + 1] = (x >> sf) as i32;
            exact[i] = x;
            if i < 2 {
                self.sat(i, self.mac[i + 1], lm);
            } else {
                // La profondeur se vérifie toujours avec le même décalage.
                deep = (x >> 12) as i32;
                if !(-0x8000..=0x7FFF).contains(&deep) { self.flag |= 1 << 22 }
                self.ir[3] = self.mac[3].clamp(if lm { 0 } else { -0x8000 }, 0x7FFF) as i16;
            }
        }
        self.push_z(deep);
        let q = self.divide();
        let mut p = [0; 2];
        for i in 0..2 {
            let ir = self.ir[i + 1] as i64;
            let s = self.mac0(q * if self.wide && i == 0 { ir * 3 / 4 } else { ir } + self.ofs[i] as i64) >> 16;
            if !(-0x400..=0x3FF).contains(&s) { self.flag |= 1 << (14 - i) }
            p[i] = s.clamp(-0x400, 0x3FF) as i16;
        }
        self.push_xy(p);
        if self.precise {
            let z = (exact[2] as f32 / 4096.0).max(self.h as f32 / 2.0).max(1.0);
            let at = |i: usize, k: f32| self.ofs[i] as f32 / 65536.0 + exact[i] as f32 / 4096.0 * k * self.h as f32 / z;
            let e = [at(0, if self.wide { 0.75 } else { 1.0 }), at(1, 1.0), z];
            // Hors de l'écran ou trop près, la puce triche : on la suit.
            if self.count < 3 && sf == 12 && (e[0] - p[0] as f32 - 0.5).abs() < 1.5 && (e[1] - p[1] as f32 - 0.5).abs() < 1.5 {
                self.points[self.count] = (join(p[0], p[1]), e);
                self.count += 1;
            }
        }
        if last {
            let v = self.mac0(q * self.dqa as i64 + self.dqb as i64);
            self.sat0(v >> 12);
        }
    }

    fn push_color(&mut self) {
        let mut c = self.rgbc & 0xFF00_0000;
        for i in 0..3 {
            let v = self.mac[i + 1] >> 4;
            if !(0..=255).contains(&v) { self.flag |= 1 << (21 - i) }
            c |= (v.clamp(0, 255) as u32) << (i * 8);
        }
        self.rgb = [self.rgb[1], self.rgb[2], c];
    }
    fn paint(&self, c: u32) -> [i64; 3] {
        std::array::from_fn(|i| ((c >> (i * 8) & 255) as i64) << 4)
    }
    /// Mêle la couleur au loin, selon la distance.
    fn fade(&mut self, v: [i64; 3], sf: u32, lm: bool) {
        let far = std::array::from_fn(|i| ((self.t[2][i] as i64) << 12) - v[i]);
        self.put(far, sf, false);
        let z = self.ir[0] as i64;
        self.put(std::array::from_fn(|i| self.ir[i + 1] as i64 * z + v[i]), sf, lm);
    }
    /// `how` : 0 lumière seule, 1 avec la couleur du sommet, 2 et la couleur au loin.
    fn light(&mut self, k: usize, how: u8, sf: u32, lm: bool) {
        let m = self.m[1];
        self.turn(&m, self.v[k], [0; 3], sf, lm);
        self.tint(how, sf, lm);
    }
    fn tint(&mut self, how: u8, sf: u32, lm: bool) {
        let (m, v, t) = (self.m[2], [self.ir[1], self.ir[2], self.ir[3]], self.t[1]);
        self.turn(&m, v, t, sf, lm);
        if how > 0 {
            let c = self.paint(self.rgbc);
            let v = std::array::from_fn(|i| c[i] * self.ir[i + 1] as i64);
            if how == 2 { self.fade(v, sf, lm) } else { self.put(v, sf, lm) }
        }
        self.push_color();
    }

    /// Exécute un ordre ; rend le nombre de cycles.
    pub fn run(&mut self, i: u32) -> u64 {
        self.flag = 0;
        let (sf, lm) = ((i >> 19 & 1) * 12, i >> 10 & 1 != 0);
        let ir = |g: &Self| [g.ir[1] as i64, g.ir[2] as i64, g.ir[3] as i64];
        let time = match i & 63 {
            0x01 => { self.project(0, sf, lm, true); 15 }
            0x30 => { (0..3).for_each(|k| self.project(k, sf, lm, k == 2)); 23 }
            0x06 => {
                let [a, b, c] = self.sxy.map(|p| p.map(|v| v as i64));
                self.mac0(a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
                8
            }
            0x0C => {
                let (v, d) = (ir(self), [self.m[0][0][0] as i64, self.m[0][1][1] as i64, self.m[0][2][2] as i64]);
                self.put([v[2] * d[1] - v[1] * d[2], v[0] * d[2] - v[2] * d[0], v[1] * d[0] - v[0] * d[1]], sf, lm);
                6
            }
            0x10 => { let c = self.paint(self.rgbc).map(|c| c << 12); self.fade(c, sf, lm); self.push_color(); 8 }
            0x2A => { for _ in 0..3 { let c = self.paint(self.rgb[0]).map(|c| c << 12); self.fade(c, sf, lm); self.push_color() } 17 }
            0x11 => { let v = ir(self).map(|v| v << 12); self.fade(v, sf, lm); self.push_color(); 8 }
            0x12 => { self.mvmva(i, sf, lm); 8 }
            0x13 => { self.light(0, 2, sf, lm); 19 }
            0x16 => { (0..3).for_each(|k| self.light(k, 2, sf, lm)); 44 }
            0x1B => { self.light(0, 1, sf, lm); 17 }
            0x3F => { (0..3).for_each(|k| self.light(k, 1, sf, lm)); 39 }
            0x1E => { self.light(0, 0, sf, lm); 14 }
            0x20 => { (0..3).for_each(|k| self.light(k, 0, sf, lm)); 30 }
            0x1C => { self.tint(1, sf, lm); 11 }
            0x14 => { self.tint(2, sf, lm); 13 }
            0x28 => { let v = ir(self).map(|v| v * v); self.put(v, sf, lm); 5 }
            0x29 => {
                let (c, v) = (self.paint(self.rgbc), ir(self));
                self.fade(std::array::from_fn(|i| c[i] * v[i]), sf, lm);
                self.push_color();
                8
            }
            0x2D | 0x2E => {
                let four = i & 63 == 0x2E;
                let sum: i64 = self.sz[!four as usize..].iter().map(|z| *z as i64).sum();
                let v = self.mac0(self.zsf[four as usize] as i64 * sum) >> 12;
                if !(0..=0xFFFF).contains(&v) { self.flag |= 1 << 18 }
                self.otz = v.clamp(0, 0xFFFF) as u16;
                if four { 6 } else { 5 }
            }
            0x3D => { let (v, z) = (ir(self), self.ir[0] as i64); self.put(v.map(|v| v * z), sf, lm); self.push_color(); 5 }
            0x3E => {
                let (v, z) = (ir(self), self.ir[0] as i64);
                self.put(std::array::from_fn(|i| ((self.mac[i + 1] as i64) << sf) + v[i] * z), sf, lm);
                self.push_color();
                5
            }
            _ => 1,
        };
        self.sum_flags();
        time
    }

    fn mvmva(&mut self, i: u32, sf: u32, lm: bool) {
        let m = match i >> 17 & 3 {
            3 => {
                let (r, t) = ((self.rgbc << 4 & 0xFF0) as i16, &self.m[0]);
                [[-r, r, self.ir[0]], [t[0][2]; 3], [t[1][1]; 3]]
            }
            k => self.m[k as usize],
        };
        let v = match i >> 15 & 3 { 3 => [self.ir[1], self.ir[2], self.ir[3]], k => self.v[k as usize] };
        match i >> 13 & 3 {
            2 => {
                // Défaut de la puce : la couleur au loin ne compte que dans les témoins.
                for k in 0..3 {
                    let x = self.long(k, ((self.t[2][k] as i64) << 12) + m[k][0] as i64 * v[0] as i64);
                    self.sat(k, (x >> sf) as i32, false);
                    let x = self.long(k, m[k][1] as i64 * v[1] as i64);
                    let x = self.long(k, x + m[k][2] as i64 * v[2] as i64);
                    self.mac[k + 1] = (x >> sf) as i32;
                }
                (0..3).for_each(|k| self.sat(k, self.mac[k + 1], lm));
            }
            3 => self.turn(&m, v, [0; 3], sf, lm),
            k => self.turn(&m, v, self.t[k as usize], sf, lm),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_a_point_in_front() {
        let mut g = Gte::default();
        // Rotation nulle, point à 1000 de distance, écran à 500.
        (g.write(32, 0x1000), g.write(34, 0x1000), g.write(36, 0x1000));
        g.write(39, 1000);
        (g.write(56, 160 << 16), g.write(57, 120 << 16), g.write(58, 500));
        (g.write(0, join(100, (-50i16) as i16)), g.write(1, 0));
        g.run(0x18_0001);
        assert_eq!(pair(g.read(14)), [210, 95]);
        assert_eq!((g.read(19), g.read(63)), (1000, 0));
        assert_eq!(g.read(37), 0);
    }

    #[test]
    fn counts_leading_bits() {
        let mut g = Gte::default();
        for (v, n) in [(0, 32), (!0, 32), (1, 31), (0xF000_0000, 4)] {
            g.write(30, v);
            assert_eq!(g.read(31), n);
        }
    }
}
