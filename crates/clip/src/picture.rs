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

pub struct Scaler { pub size: (usize, usize), from: (usize, usize), columns: Vec<(usize, u32)>, rows: Vec<(usize, u32)>, lines: [Vec<[u8; 4]>; 4],
    /// Les points d'arrivée qui se suivent comme ceux de départ : où, depuis quel point, combien.
    runs: Vec<(usize, usize, usize)> }

/// `p` sur 256 de `b`, le reste de `a` : deux couleurs à la fois dans un même nombre.
#[inline(always)]
fn mix(a: [u8; 4], b: [u8; 4], p: u32) -> [u8; 4] {
    const HALF: u32 = 0x00FF_00FF;
    let (a, b, q) = (u32::from_le_bytes(a), u32::from_le_bytes(b), 256 - p);
    let even = (((a & HALF) * q + (b & HALF) * p) >> 8) & HALF;
    let odd = (((a >> 8) & HALF) * q + ((b >> 8) & HALF) * p) & !HALF;
    (even | odd).to_le_bytes()
}

fn blend<'a>(a: &[[u8; 4]], b: &[[u8; 4]], p: u32, out: &'a mut Vec<[u8; 4]>) -> &'a [[u8; 4]] {
    out.clear();
    out.extend(a.iter().zip(b).map(|(a, b)| mix(*a, *b, p)));
    out
}

/// La lumière d'une ligne. Tout tient sur seize bits : le processeur en fait huit à la fois.
fn light(px: &[[u8; 4]], to: &mut [u8]) {
    for (o, c) in to.iter_mut().zip(px) {
        *o = 16 + ((66 * c[0] as u16 + 129 * c[1] as u16 + 25 * c[2] as u16 + 128) >> 8) as u8;
    }
}

/// Les couleurs de deux lignes, une pour quatre points.
fn tint(a: &[[u8; 4]], b: &[[u8; 4]], to: &mut [u8]) {
    for ((o, a), b) in to.as_chunks_mut::<2>().0.iter_mut().zip(a.as_chunks::<2>().0).zip(b.as_chunks::<2>().0) {
        let [r, g, b]: [i16; 3] = std::array::from_fn(|c| ((a[0][c] as u16 + a[1][c] as u16 + b[0][c] as u16 + b[1][c] as u16 + 2) >> 2) as i16);
        // Au pire 112 x 255 + 128 : pas de débordement.
        o[0] = (128 + ((-38 * r - 74 * g + 112 * b + 128) >> 8)) as u8;
        o[1] = (128 + ((112 * r - 94 * g - 18 * b + 128) >> 8)) as u8;
    }
}

impl Scaler {
    pub fn new(size: (usize, usize)) -> Self { Self { size, from: (0, 0), columns: vec![], rows: vec![], lines: Default::default(), runs: vec![] } }

    /// Une ligne d'arrivée : celle du jeu si elle a déjà la bonne taille, sinon calculée dans `out`.
    fn line<'a>(&self, px: &'a [[u8; 4]], y: usize, (tall, side, out): (&mut Vec<[u8; 4]>, &mut Vec<[u8; 4]>, &'a mut Vec<[u8; 4]>)) -> &'a [[u8; 4]] {
        let w = self.from.0;
        let (n, part) = self.rows[y];
        let a = &px[n * w..][..w];
        if w == self.size.0 && part == 0 { return a }
        let b = &px[(n + 1).min(self.from.1 - 1) * w..][..w];
        if w == self.size.0 { return blend(a, b, part, out) }
        // En hauteur d'abord, toute la ligne d'un coup, puis en largeur.
        let a = if part == 0 { a } else { blend(a, b, part, tall) };
        // Une petite image très agrandie n'a que des morceaux d'un point ou deux : autant aller droit au but.
        if self.runs.len() * 8 > self.size.0 {
            out.clear();
            out.extend(self.columns.iter().map(|&(x, p)| mix(a[x], a[(x + 1).min(w - 1)], p)));
            return out
        }
        // Les voisins de gauche et de droite sont rangés par morceaux, puis mélangés plusieurs à la fois.
        let to = self.size.0;
        side.resize(2 * to, [0; 4]);
        let (left, right) = side.split_at_mut(to);
        for &(at, x, n) in &self.runs {
            left[at..at + n].copy_from_slice(&a[x..x + n]);
            let most = n.min(w - 1 - x);
            right[at..at + most].copy_from_slice(&a[x + 1..x + 1 + most]);
            if most < n { right[at + most] = a[w - 1] }
        }
        out.clear();
        out.extend(left.iter().zip(right).zip(&self.columns).map(|((a, b), c)| mix(*a, *b, c.1)));
        out
    }

    /// Remplit une image NV12 : la lumière, puis à la ligne `rows` les couleurs, une pour quatre points.
    pub fn fill(&mut self, px: &[[u8; 4]], from: (usize, usize), to: &mut [u8], stride: usize, rows: usize) {
        let (w, h) = self.size;
        if stride < w || to.len() < stride * rows + stride * (h / 2 - 1) + w { return }
        if self.from != from {
            (self.from, self.columns, self.rows) = (from, table(from.0, w), table(from.1, h));
            self.runs.clear();
            for (i, &(x, _)) in self.columns.iter().enumerate() {
                match self.runs.last_mut() {
                    Some((at, start, n)) if *start + i - *at == x => *n += 1,
                    _ => self.runs.push((i, x, 1)),
                }
            }
        }
        let (luma, chroma) = to.split_at_mut(stride * rows);
        let [mut one, mut two, mut tall, mut side] = std::mem::take(&mut self.lines);
        for y in (0..h).step_by(2) {
            // Une ligne répétée ne se recalcule pas.
            let same = |a: usize, b: usize| self.rows[a] == self.rows[b] && self.rows[a].1 == 0;
            let again = y >= 2 && same(y, y - 1) && same(y, y - 2) && same(y, y + 1);
            if again {
                luma.copy_within((y - 2) * stride..y * stride, y * stride);
                chroma.copy_within((y / 2 - 1) * stride..(y / 2 - 1) * stride + w, y / 2 * stride);
                continue;
            }
            let (a, b) = (self.line(px, y, (&mut tall, &mut side, &mut one)), self.line(px, y + 1, (&mut tall, &mut side, &mut two)));
            light(a, &mut luma[y * stride..][..w]);
            light(b, &mut luma[(y + 1) * stride..][..w]);
            tint(a, b, &mut chroma[y / 2 * stride..][..w]);
        }
        self.lines = [one, two, tall, side];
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
        // Une image déjà à la bonne taille passe telle quelle, avec les mêmes couleurs.
        let mut s = Scaler::new((16, 16));
        let px: Vec<[u8; 4]> = (0..256).map(|i| [[255; 4], [255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]][i / 2 % 4]).collect();
        let mut to = vec![0; 16 * 16 * 3 / 2];
        s.fill(&px, (16, 16), &mut to, 16, 16);
        assert_eq!(to[..8], [235, 235, 82, 82, 144, 144, 41, 41]);
        assert_eq!(to[256..264], [128, 128, 90, 240, 54, 34, 240, 110]);
        // Une largeur qui ne tombe pas juste mélange les deux voisins à la frontière.
        assert_eq!(table(2, 3), [(0, 0), (0, 128), (1, 0)]);
    }
    /// `cargo test --release -p clip speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        for (from, size) in [((960, 720), (960, 720)), ((960, 672), (896, 672)), ((1280, 896), (960, 720)), ((640, 480), (640, 480)), ((320, 240), (640, 480)), ((256, 224), (592, 448))] {
            let px: Vec<[u8; 4]> = (0..from.0 * from.1).map(|i| [i as u8, (i >> 3) as u8, (i >> 7) as u8, 255]).collect();
            let (mut s, mut to, t) = (Scaler::new(size), vec![0; size.0 * size.1 * 3 / 2], std::time::Instant::now());
            (0..200).for_each(|_| s.fill(std::hint::black_box(&px), from, std::hint::black_box(&mut to), size.0, size.1));
            println!("{from:?} -> {size:?} : {:.2} ms", t.elapsed().as_secs_f64() * 5.0);
        }
    }
}
