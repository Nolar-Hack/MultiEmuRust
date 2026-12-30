//! Décodeur des vidéos : des blocs comprimés y entrent, des pixels en sortent.

use emu_core::persist;
use std::collections::VecDeque;

static ORDER: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// File de longueur variable, gardée dans un tampon fixe pour les sauvegardes.
#[derive(Default)]
struct Queue(VecDeque<u32>);
impl emu_core::Persist for Queue {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        let mut n = self.0.len();
        n.persist(s);
        // Une sauvegarde abîmée ne doit pas réclamer une mémoire démesurée.
        self.0.resize(n.min(1 << 18), 0);
        self.0.iter_mut().for_each(|v| v.persist(s));
    }
}

#[derive(Default)]
pub struct Mdec {
    command: u32,
    left: u32,
    quant: [[u8; 32]; 4],
    scale: [[i16; 32]; 2],
    input: Queue,
    output: Queue,
    /// Demandes de transfert permises.
    ask: u32,
    word: u32,
}
persist!(Mdec { command, left, quant, scale, input, output, ask, word });

impl Mdec {
    /// L'entrée est petite : tant que des pixels attendent, elle ne prend pas l'image suivante.
    pub fn full(&self) -> bool {
        self.command >> 29 == 1 && !self.output.0.is_empty() && self.input.0.len() >= 64
    }
    pub fn pull(&mut self) -> Option<u32> {
        let v = self.output.0.pop_front();
        if self.output.0.is_empty() { self.decode() }
        v.or_else(|| self.output.0.pop_front())
    }
    pub fn control(&mut self, v: u32) {
        if v >> 31 != 0 {
            (self.command, self.left, self.word) = (0, 0, 0);
            self.input.0.clear();
            self.output.0.clear();
        }
        self.ask = v >> 29 & 3;
    }
    pub fn status(&self, waiting: bool) -> u32 {
        let out = !self.output.0.is_empty();
        // Occupé tant qu'il reste un morceau d'image à rendre, même si tout est déjà entré :
        // les jeux s'y fient pour savoir si une tranche va encore venir.
        let busy = self.left > 0 || waiting || out || self.command >> 29 == 1 && !self.input.0.is_empty();
        (self.left.wrapping_sub(1) & 0xFFFF) | 4 << 16 | (self.command >> 25 & 15) << 23 | ((out && self.ask & 1 != 0) as u32) << 27
            | ((self.left > 0 && self.ask & 2 != 0) as u32) << 28 | (busy as u32) << 29 | (self.full() as u32) << 30 | (!out as u32) << 31
    }

    pub fn push(&mut self, v: u32) {
        if self.left == 0 {
            (self.command, self.word) = (v, 0);
            self.left = match v >> 29 { 1 => { let n = v & 0xFFFF; if n == 0 { 0x1_0000 } else { n } } 2 => if v & 1 != 0 { 32 } else { 16 }, 3 => 32, _ => 0 };
            self.input.0.clear();
            if self.left > 0 { self.output.0.clear() }
            return;
        }
        self.left -= 1;
        let w = self.word as usize;
        self.word += 1;
        match self.command >> 29 {
            2 => { let t = &mut self.quant.as_flattened_mut()[w * 4..w * 4 + 4]; t.copy_from_slice(&v.to_le_bytes()) }
            3 => { let t = &mut self.scale.as_flattened_mut()[w * 2..w * 2 + 2]; (t[0], t[1]) = (v as i16, (v >> 16) as i16) }
            _ => {
                self.input.0.push_back(v & 0xFFFF);
                self.input.0.push_back(v >> 16);
                if self.output.0.len() < 384 && (self.left == 0 || self.input.0.len() >= 768) { self.decode() }
            }
        }
    }

    /// Un bloc de 8 sur 8, ou rien s'il en manque un morceau.
    fn block(&self, at: &mut usize, chroma: bool) -> Option<[i32; 64]> {
        let q = &self.quant.as_flattened()[if chroma { 64 } else { 0 }..][..64];
        let mut next = || { let v = self.input.0.get(*at).copied(); *at += 1; v };
        let mut v = next()?;
        while v == 0xFE00 { v = next()? }
        let (scale, mut k, mut b) = (v as i32 >> 10, 0, [0; 64]);
        let ten = |v: u32| ((v << 22) as i32) >> 22;
        let mut x = if scale == 0 { ten(v) * 2 } else { ten(v) * q[0] as i32 };
        loop {
            b[if scale == 0 { k } else { ORDER[k] as usize }] = x.clamp(-1024, 1023);
            if k == 63 { break }
            // La marque de fin peut manquer quand les données s'arrêtent là.
            let Some(v) = next() else { if self.left == 0 { break } else { return None } };
            k += (v as usize >> 10) + 1;
            if k > 63 { break }
            x = if scale == 0 { ten(v) * 2 } else { (ten(v) * q[k] as i32 * scale + 4) >> 3 };
        }
        Some(self.transform(b))
    }
    fn transform(&self, mut b: [i32; 64]) -> [i32; 64] {
        let m = self.scale.as_flattened();
        for pass in 0..2 {
            let mut out = [0; 64];
            for x in 0..8 {
                for z in 0..8 {
                    let s = (m[x + z * 8] >> 3) as i32;
                    if s == 0 { continue }
                    for y in 0..8 { out[x + y * 8] += b[y + z * 8] * s }
                }
            }
            b = out.map(|v| (v + 0xFFF) >> 13);
            if pass == 1 { b = b.map(|v| v.clamp(-128, 127)) }
        }
        b
    }

    fn decode(&mut self) {
        if self.command >> 29 != 1 { return }
        let (depth, signed, top) = (self.command >> 27 & 3, self.command >> 26 & 1 != 0, (self.command >> 25 & 1) << 15);
        let level = |v: i32| (v.clamp(-128, 127) + if signed { 0 } else { 128 }) as u32 & 255;
        while self.output.0.len() < 384 && !self.input.0.is_empty() {
            let mut at = 0;
            if depth < 2 {
                let Some(y) = self.block(&mut at, false) else { return self.starve() };
                self.input.0.drain(..at.min(self.input.0.len()));
                if depth == 0 {
                    for r in y.chunks(8) { self.output.0.push_back(r.iter().enumerate().fold(0, |v, (i, p)| v | level(*p) >> 4 << (i * 4))) }
                } else {
                    for r in y.chunks(4) { self.output.0.push_back(r.iter().enumerate().fold(0, |v, (i, p)| v | level(*p) << (i * 8))) }
                }
                continue;
            }
            let mut b = [[0; 64]; 6];
            for (i, b) in b.iter_mut().enumerate() {
                let Some(v) = self.block(&mut at, i < 2) else { return self.starve() };
                *b = v;
            }
            self.input.0.drain(..at.min(self.input.0.len()));
            let mut bits = (0u64, 0);
            for y in 0..16 {
                for x in 0..16 {
                    let l = b[2 + x / 8 + y / 8 * 2][x % 8 + y % 8 * 8];
                    let (r, u) = (b[0][x / 2 + y / 2 * 8], b[1][x / 2 + y / 2 * 8]);
                    let c = [l + (1436 * r >> 10), l + (-352 * u - 731 * r >> 10), l + (1816 * u >> 10)].map(level);
                    let (v, n) = if depth == 2 { (c[0] | c[1] << 8 | c[2] << 16, 24) } else { (c[0] >> 3 | c[1] >> 3 << 5 | c[2] >> 3 << 10 | top, 16) };
                    bits = (bits.0 | (v as u64) << bits.1, bits.1 + n);
                    if bits.1 >= 32 { self.output.0.push_back(bits.0 as u32); bits = (bits.0 >> 32, bits.1 - 32) }
                }
            }
        }
    }
    /// Fin des données : ce qui reste n'est que du remplissage.
    fn starve(&mut self) {
        if self.left == 0 { self.input.0.clear() }
    }
}
