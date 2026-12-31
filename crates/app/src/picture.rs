//! Retouches de l'image communes à toutes les consoles, faites avant le shader :
//! couleurs, bords coupés, rotation.

use emu_core::{Frame, Pointer, Settings};

#[derive(Clone, PartialEq)]
pub struct Picture {
    /// Correspondance par niveau : luminosité, contraste et gamma réunis.
    curve: [[u8; 256]; 3],
    saturation: i32,
    /// haut, bas, gauche, droite
    crop: [usize; 4],
    turns: usize,
}

impl Picture {
    pub fn new(s: &Settings) -> Self {
        let f = |k: &str| s.int(k) as f32 / 100.0;
        let (b, c, g) = (f("video.brightness"), f("video.contrast"), f("video.gamma").max(0.01));
        let warm = f("video.warmth");
        Self {
            // Chaud : le bleu baisse, le vert un peu ; froid : le rouge baisse.
            curve: [(-warm).max(0.0) * 0.4, warm.abs() * 0.12, warm.max(0.0) * 0.5].map(|cut| std::array::from_fn(|i| {
                let v = (i as f32 / 255.0).powf(1.0 / g) * b;
                (((v - 0.5) * c + 0.5).clamp(0.0, 1.0) * (1.0 - cut) * 255.0).round() as u8
            })),
            saturation: s.int("video.saturation") as i32,
            crop: ["top", "bottom", "left", "right"].map(|k| s.int(&format!("video.crop_{k}")) as usize),
            turns: s.text("video.rotate").parse::<usize>().unwrap_or(0) / 90 % 4,
        }
    }

    /// Bords réellement coupés : il reste toujours une image.
    fn edges(&self, f: &Frame) -> [usize; 4] {
        let [t, b, l, r] = self.crop;
        if t + b < f.height && l + r < f.width { [t, b, l, r] } else { [0; 4] }
    }

    /// Rien à retoucher ni à tourner.
    fn neutral(&self) -> bool {
        self.saturation == 100 && self.turns == 0 && self.curve.iter().all(|c| c.iter().enumerate().all(|(i, v)| i == *v as usize))
    }

    fn color(&self, p: [u8; 4]) -> [u8; 4] {
        let mut c = p;
        if self.saturation != 100 {
            let grey = (p[0] as i32 * 77 + p[1] as i32 * 150 + p[2] as i32 * 29) >> 8;
            for v in &mut c[..3] {
                *v = (grey + (*v as i32 - grey) * self.saturation / 100).clamp(0, 255) as u8;
            }
        }
        [self.curve[0][c[0] as usize], self.curve[1][c[1] as usize], self.curve[2][c[2] as usize], p[3]]
    }

    /// Tout sauf le son, qui reste dans `src`.
    pub fn apply(&self, src: &Frame, out: &mut Frame) {
        let [t, b, l, r] = self.edges(src);
        let (w, h) = (src.width - l - r, src.height - t - b);
        let flat = self.turns % 2 == 0;
        (out.width, out.height) = if flat { (w, h) } else { (h, w) };
        out.pixel_aspect = if flat { src.pixel_aspect } else { 1.0 / src.pixel_aspect };
        out.pixels.clear();
        // Le cas ordinaire : une simple copie, bien plus rapide sur une image fine.
        if self.neutral() {
            for y in t..t + h {
                out.pixels.extend_from_slice(&src.pixels[y * src.width + l..][..w]);
            }
            return;
        }
        for y in 0..out.height {
            out.pixels.extend((0..out.width).map(|x| {
                let (sx, sy) = match self.turns {
                    0 => (x, y),
                    1 => (y, h - 1 - x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (w - 1 - y, x),
                };
                self.color(src.pixels[(t + sy) * src.width + l + sx])
            }));
        }
    }

    /// De la position sur l'image affichée à celle sur l'image de la console.
    pub fn pointer(&self, p: Pointer, src: &Frame) -> Pointer {
        if src.width == 0 {
            return p;
        }
        let (x, y) = match self.turns {
            0 => (p.x, p.y),
            1 => (p.y, 1.0 - p.x),
            2 => (1.0 - p.x, 1.0 - p.y),
            _ => (1.0 - p.y, p.x),
        };
        let [t, b, l, r] = self.edges(src).map(|v| v as f32);
        let (w, h) = (src.width as f32, src.height as f32);
        Pointer { x: (l + x * (w - l - r)) / w, y: (t + y * (h - t - b)) / h, ..p }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_settings_change_nothing_and_pointer_follows_rotation() {
        let mut s = Settings::with_defaults(crate::options::OPTIONS);
        let src = Frame { width: 5, height: 3, pixels: (0..15).map(|i| [i * 17, 255 - i, i, 255]).collect(), ..Default::default() };
        let mut out = Frame::default();
        Picture::new(&s).apply(&src, &mut out);
        assert!(out.pixels == src.pixels);

        s.0.insert("video.crop_left".into(), emu_core::Value::Int(1));
        for turn in ["0", "90", "180", "270"] {
            s.0.insert("video.rotate".into(), emu_core::Value::Text(turn.into()));
            let p = Picture::new(&s);
            p.apply(&src, &mut out);
            // Le pixel montré sous le pointeur est bien celui que la console reçoit.
            for y in 0..out.height {
                for x in 0..out.width {
                    let at = Pointer { x: (x as f32 + 0.5) / out.width as f32, y: (y as f32 + 0.5) / out.height as f32, down: true };
                    let q = p.pointer(at, &src);
                    let i = (q.y * 3.0) as usize * 5 + (q.x * 5.0) as usize;
                    assert_eq!(out.pixels[y * out.width + x], src.pixels[i], "{turn} {x} {y}");
                }
            }
        }
    }
}
