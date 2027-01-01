//! Agrandir l'image du jeu sans la rendre floue, et la mettre aux couleurs d'une vidéo (NV12).

/// Taille de la vidéo : un multiple de 16, que tous les encodeurs acceptent.
pub fn size(w: usize, h: usize, aspect: f64) -> (usize, usize) {
    // Agrandie d'un nombre entier de fois ; une image déjà fine est ramenée sous 720 lignes.
    let zoom = if h > 720 { 720.0 / h as f64 } else { (576 / h).max(1) as f64 };
    let round = |v: f64| ((v / 16.0).round() as usize).max(4) * 16;
    (round((w as f64 * aspect * zoom).min(1280.0)), round(h as f64 * zoom))
}

/// Pour chaque point d'arrivée : le point de départ, et la part du suivant sur 256.
fn table(from: usize, to: usize) -> Vec<(usize, u32)> {
    (0..to).map(|i| {
        let (a, b) = (i * from, (i + 1) * from);
        let (n, last) = (a / to, (b - 1) / to);
        // À cheval sur deux points : chacun compte pour ce qu'il couvre.
        (n, if last > n { ((b - (n + 1) * to).min(from) * 256 / from) as u32 } else { 0 })
    }).collect()
}

pub struct Scaler { pub size: (usize, usize), from: (usize, usize), columns: Vec<(usize, u32)>, rows: Vec<(usize, u32)>, lines: [Vec<[i32; 3]>; 2] }

impl Scaler {
    pub fn new(size: (usize, usize)) -> Self { Self { size, from: (0, 0), columns: vec![], rows: vec![], lines: Default::default() } }

    fn line(&self, px: &[[u8; 4]], y: usize, out: &mut Vec<[i32; 3]>) {
        let w = self.from.0;
        let (n, part) = self.rows[y];
        let a = &px[n * w..][..w];
        let b = &px[(n + 1).min(self.from.1 - 1) * w..][..w];
        let mix = |a: [u8; 4], b: [u8; 4], p: u32| -> [u8; 4] { std::array::from_fn(|c| ((a[c] as u32 * (256 - p) + b[c] as u32 * p) >> 8) as u8) };
        let at = |x: usize| if part == 0 { a[x] } else { mix(a[x], b[x], part) };
        out.clear();
        out.extend(self.columns.iter().map(|&(x, p)| {
            let c = if p == 0 { at(x) } else { mix(at(x), at((x + 1).min(w - 1)), p) };
            [c[0] as i32, c[1] as i32, c[2] as i32]
        }));
    }

    /// Remplit une image NV12 : la lumière, puis à la ligne `rows` les couleurs, une pour quatre points.
    pub fn fill(&mut self, px: &[[u8; 4]], from: (usize, usize), to: &mut [u8], stride: usize, rows: usize) {
        let (w, h) = self.size;
        if stride < w || to.len() < stride * rows + stride * (h / 2 - 1) + w { return }
        if self.from != from {
            (self.from, self.columns, self.rows) = (from, table(from.0, w), table(from.1, h));
        }
        let (luma, chroma) = to.split_at_mut(stride * rows);
        let mut lines = std::mem::take(&mut self.lines);
        for y in (0..h).step_by(2) {
            // Une ligne répétée ne se recalcule pas.
            let same = |a: usize, b: usize| self.rows[a] == self.rows[b] && self.rows[a].1 == 0;
            let again = y >= 2 && same(y, y - 1) && same(y, y - 2) && same(y, y + 1);
            if again {
                luma.copy_within((y - 2) * stride..y * stride, y * stride);
                chroma.copy_within((y / 2 - 1) * stride..(y / 2 - 1) * stride + w, y / 2 * stride);
                continue;
            }
            for k in 0..2 {
                self.line(px, y + k, &mut lines[k]);
                for (o, c) in luma[(y + k) * stride..][..w].iter_mut().zip(&lines[k]) {
                    *o = (16 + ((66 * c[0] + 129 * c[1] + 25 * c[2] + 128) >> 8)) as u8;
                }
            }
            let (a, b) = (lines[0].chunks_exact(2), lines[1].chunks_exact(2));
            for (o, (a, b)) in chroma[y / 2 * stride..][..w].chunks_exact_mut(2).zip(a.zip(b)) {
                let [r, g, b]: [i32; 3] = std::array::from_fn(|c| (a[0][c] + a[1][c] + b[0][c] + b[1][c] + 2) >> 2);
                o[0] = (128 + ((-38 * r - 74 * g + 112 * b + 128) >> 8)) as u8;
                o[1] = (128 + ((112 * r - 94 * g - 18 * b + 128) >> 8)) as u8;
            }
        }
        self.lines = lines;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_console_gets_a_clean_size() {
        assert_eq!(size(160, 144, 1.0), (640, 576));
        assert_eq!(size(240, 160, 1.0), (720, 480));
        assert_eq!(size(256, 224, 8.0 / 7.0), (592, 448));
        assert_eq!(size(480, 272, 1.0), (960, 544));
        assert_eq!(size(1280, 960, 1.0), (960, 720));
    }
    #[test]
    fn colours_and_edges_survive() {
        let mut s = Scaler::new((64, 64));
        // Quatre carrés : noir, blanc, rouge, bleu.
        let px = [[0, 0, 0, 255], [255; 4], [255, 0, 0, 255], [0, 0, 255, 255]];
        let mut to = vec![0; 80 * 70 + 80 * 32];
        s.fill(&px, (2, 2), &mut to, 80, 70);
        assert_eq!([to[0], to[63], to[63 * 80], to[63 * 80 + 63]], [16, 235, 82, 41]);
        assert_eq!([to[31], to[32]], [16, 235]);
        let c = &to[80 * 70..];
        assert_eq!([c[0], c[1], c[31 * 80], c[31 * 80 + 1], c[31 * 80 + 62], c[31 * 80 + 63]], [128, 128, 90, 240, 240, 110]);
        // Une largeur qui ne tombe pas juste mélange les deux voisins à la frontière.
        assert_eq!(table(2, 3), [(0, 0), (0, 128), (1, 0)]);
    }
}
