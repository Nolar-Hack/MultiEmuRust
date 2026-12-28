//! Images de Pokémon, dépliées depuis la cartouche.

use crate::{Gb, Picture};

struct Bits<'a> { gb: Gb<'a>, bank: u8, at: u16, left: u8, byte: u8 }

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        if self.left == 0 {
            self.byte = self.gb.rom(self.bank, self.at);
            self.at = self.at.wrapping_add(1);
            self.left = 8;
        }
        self.left -= 1;
        (self.byte >> self.left & 1) as u32
    }
    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| v << 1 | self.bit())
    }
}

/// Première génération. Rend la taille en cases et le rang de couleur de chaque pixel.
pub fn unpack_first(gb: Gb, bank: u8, at: u16) -> Option<(usize, usize, Vec<u8>)> {
    let size = gb.rom(bank, at);
    let (tw, th) = ((size >> 4) as usize, (size & 15) as usize);
    if !(1..=7).contains(&tw) || !(1..=7).contains(&th) {
        return None;
    }
    let (w, h) = (tw * 8, th * 8);
    let mut b = Bits { gb, bank, at: at.wrapping_add(1), left: 0, byte: 0 };
    // Un plan par bit de couleur ; le premier lu n'est pas toujours le même.
    let first = b.bit() as usize;
    let mut planes = [vec![0u8; w * h], vec![0u8; w * h]];
    let mut mode = 0;
    for turn in 0..2 {
        if turn == 1 && b.bit() == 1 {
            mode = 1 + b.bit();
        }
        let plane = &mut planes[first ^ turn];
        let total = w * h / 2;
        let mut n = 0;
        // Paires de pixels rangées par colonnes.
        let mut put = |n: usize, v: u32| {
            let (x, y) = (n / h * 2, n % h);
            plane[y * w + x] = (v >> 1) as u8;
            plane[y * w + x + 1] = (v & 1) as u8;
        };
        let mut zeros = b.bit() == 0;
        while n < total {
            if zeros {
                let mut len = 1;
                while b.bit() == 1 {
                    len += 1;
                    if len > 16 {
                        return None;
                    }
                }
                n += ((1usize << len) - 1) + b.bits(len) as usize;
                zeros = false;
            } else {
                match b.bits(2) {
                    0 => zeros = true,
                    v => {
                        put(n, v);
                        n += 1;
                    }
                }
            }
        }
    }
    // Chaque bit à 1 signifiait « change de couleur » en avançant sur la ligne.
    let undo = |p: &mut Vec<u8>| p.chunks_mut(w).for_each(|row| {
        let mut v = 0;
        row.iter_mut().for_each(|b| {
            v ^= *b;
            *b = v;
        });
    });
    undo(&mut planes[first]);
    if mode != 1 {
        undo(&mut planes[first ^ 1]);
    }
    if mode != 0 {
        let [a, b] = &mut planes;
        let (from, to) = if first == 0 { (a, b) } else { (b, a) };
        to.iter_mut().zip(from.iter()).for_each(|(t, f)| *t ^= *f);
    }
    let px = planes[0].iter().zip(&planes[1]).map(|(l, h)| l | h << 1).collect();
    Some((tw, th, px))
}

/// Seconde génération : compression LZ, commandes de 3 bits et longueur.
pub fn unpack_lz(gb: Gb, bank: u8, mut at: u16, limit: usize) -> Vec<u8> {
    let mut out: Vec<u8> = vec![];
    let mut next = || {
        let v = gb.rom(bank, at);
        at = at.wrapping_add(1);
        v
    };
    while out.len() < limit {
        let c = next();
        if c == 0xFF {
            break;
        }
        let (cmd, n) = if c >> 5 == 7 {
            (c >> 2 & 7, ((c as usize & 3) << 8 | next() as usize) + 1)
        } else {
            (c >> 5, (c as usize & 31) + 1)
        };
        match cmd {
            0 => (0..n).for_each(|_| out.push(next())),
            1 => {
                let v = next();
                out.extend(std::iter::repeat_n(v, n));
            }
            2 => {
                let v = [next(), next()];
                out.extend((0..n).map(|i| v[i & 1]));
            }
            3 => out.extend(std::iter::repeat_n(0, n)),
            _ => {
                let o = next();
                let from = if o & 0x80 != 0 { out.len() as isize - 1 - (o & 0x7F) as isize } else { ((o as isize) << 8) | next() as isize };
                for i in 0..n as isize {
                    let k = if cmd == 6 { from - i } else { from + i };
                    let v = usize::try_from(k).ok().and_then(|k| out.get(k).copied()).unwrap_or(0);
                    out.push(if cmd == 5 { v.reverse_bits() } else { v });
                }
            }
        }
    }
    out
}

/// Cases 2 bits rangées par colonnes, comme les images de la seconde génération.
pub fn tiles_by_column(data: &[u8], tw: usize, th: usize) -> Vec<u8> {
    let w = tw * 8;
    let mut px = vec![0; w * th * 8];
    for (t, tile) in data.chunks_exact(16).take(tw * th).enumerate() {
        for y in 0..8 {
            for x in 0..8 {
                let bit = |b: u8| b >> (7 - x) & 1;
                px[(t % th * 8 + y) * w + t / th * 8 + x] = bit(tile[y * 2]) | bit(tile[y * 2 + 1]) << 1;
            }
        }
    }
    px
}

/// Applique les couleurs et rend transparent le fond, relié au bord de l'image.
pub fn paint(tw: usize, th: usize, px: &[u8], colors: [[u8; 4]; 4]) -> Picture {
    let (w, h) = (tw * 8, th * 8);
    let mut outside = vec![false; w * h];
    let mut todo: Vec<usize> = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1).collect();
    while let Some(i) = todo.pop() {
        if px[i] != 0 || outside[i] {
            continue;
        }
        outside[i] = true;
        let (x, y) = (i % w, i / w);
        if x > 0 { todo.push(i - 1); }
        if x + 1 < w { todo.push(i + 1); }
        if y > 0 { todo.push(i - w); }
        if y + 1 < h { todo.push(i + w); }
    }
    let rgba = px.iter().zip(&outside).flat_map(|(p, out)| if *out { [0; 4] } else { colors[*p as usize & 3] }).collect();
    Picture { width: w, height: h, rgba }
}
