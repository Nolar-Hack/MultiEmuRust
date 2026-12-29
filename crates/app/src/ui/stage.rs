//! Ambiance du compagnon : les couleurs et le son du jeu en cours, quel qu'il soit.

use super::{Images, Look, mix};
use egui::{Color32, Mesh, Rect, pos2, vec2};
use emu_core::Frame;

const W: usize = 16;
const H: usize = 12;
const BANDS: usize = 14;

#[derive(Default)]
pub struct Stage {
    /// Image du jeu réduite à quelques taches de couleur, qui changent en douceur.
    glow: Vec<[f32; 3]>,
    version: u64,
    tick: u32,
    /// Force de chaque hauteur de son, de 0 à 1.
    bands: [f32; BANDS],
}

impl Stage {
    pub fn follow(&mut self, f: &Frame, tick: u32, rate: f64) {
        if tick == self.tick || f.width == 0 || f.pixels.len() < f.width * f.height {
            return;
        }
        self.tick = tick;
        // Quelques points par tache suffisent.
        let spot = |i: usize| {
            let (x, y) = (i % W, i / W);
            let mut c = [0f32; 3];
            for k in 0..9 {
                let px = (x * 3 + k % 3) * (f.width - 1) / (W * 3 - 1);
                let py = (y * 3 + k / 3) * (f.height - 1) / (H * 3 - 1);
                let p = f.pixels[py * f.width + px];
                (0..3).for_each(|j| c[j] += p[j] as f32 / 9.0);
            }
            c
        };
        let first = self.glow.is_empty();
        self.glow.resize(W * H, [0.0; 3]);
        for i in 0..W * H {
            let c = spot(i);
            for j in 0..3 {
                self.glow[i][j] += (c[j] - self.glow[i][j]) * if first { 1.0 } else { 0.08 };
            }
        }
        self.version += 1;
        // Du grave à l'aigu, par la méthode de Goertzel.
        let n = f.audio.len().min(1024);
        for (b, v) in self.bands.iter_mut().enumerate() {
            let hz = 70.0 * (90f64).powf(b as f64 / (BANDS - 1) as f64);
            let k = 2.0 * (std::f64::consts::TAU * hz / rate.max(1.0)).cos();
            let (mut s1, mut s2) = (0.0f64, 0.0f64);
            // Une fenêtre courte dans l'aigu entend toute la bande, pas une seule note.
            let n = n.min((rate / hz * 5.0) as usize).max(64.min(n));
            for a in &f.audio[..n] {
                let s = (a[0] + a[1]) as f64 * 0.5 + k * s1 - s2;
                (s2, s1) = (s1, s);
            }
            let power = (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt() / n.max(1) as f64;
            // Les aigus portent moins d'énergie : ils sont relevés pour l'œil.
            let now = ((power * (14.0 + b as f64 * 4.0)).powf(0.55) as f32).min(1.0);
            *v = if now > *v { *v + (now - *v) * 0.55 } else { *v * 0.88 + now * 0.12 };
        }
    }

    /// Lueur du jeu sur tout le fond.
    pub fn light(&self, ui: &egui::Ui, area: Rect, look: &Look, images: &mut Images) {
        if self.glow.is_empty() {
            return;
        }
        // Une mise à jour sur quatre : l'œil ne voit pas la différence.
        let t = images.get(ui.ctx(), "ambiance", self.version / 4, false, || {
            (W, H, self.glow.iter().flat_map(|c| [c[0] as u8, c[1] as u8, c[2] as u8, 255]).collect())
        });
        let light = look.panel.r() as u32 + look.panel.g() as u32 + look.panel.b() as u32 > 380;
        ui.painter().image(t.id(), area, Rect::from_min_max(pos2(0.5 / W as f32, 0.5 / H as f32), pos2(1.0 - 0.5 / W as f32, 1.0 - 0.5 / H as f32)), Color32::WHITE.gamma_multiply(if light { 0.22 } else { 0.34 }));
    }

    /// Barres du son.
    pub fn sound(&self, ui: &egui::Ui, r: Rect, look: &Look) {
        let step = r.width() / BANDS as f32;
        let mut mesh = Mesh::default();
        for (i, v) in self.bands.iter().enumerate() {
            let h = (r.height() * v).max(2.0);
            let ink = mix(look.accent, Color32::WHITE, 0.35 * v);
            mesh.add_colored_rect(Rect::from_min_size(pos2(r.left() + i as f32 * step, r.bottom() - h), vec2(step * 0.62, h)), ink);
        }
        ui.painter().add(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_low_from_high() {
        let tone = |hz: f64| {
            let audio = (0..800).map(|i| [((i as f64 * std::f64::consts::TAU * hz / 48_000.0).sin() * 0.3) as f32; 2]).collect();
            let f = Frame { width: 2, height: 2, pixels: vec![[200, 10, 10, 255]; 4], audio, ..Default::default() };
            let mut s = Stage::default();
            (1..20).for_each(|t| s.follow(&f, t, 48_000.0));
            assert!(s.glow[0][0] > 190.0 && s.glow[0][1] < 20.0);
            (0..BANDS).max_by(|a, b| s.bands[*a].total_cmp(&s.bands[*b])).unwrap()
        };
        assert!(tone(120.0) < 5 && tone(3000.0) > 8);
    }
}
