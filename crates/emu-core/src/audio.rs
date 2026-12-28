//! Rééchantillonneur stéréo commun (sinus cardinal fenêtré, polyphasé).
//! Le rapport peut varier légèrement en marche pour suivre l'horloge audio.

const TAPS: usize = 32;
const PHASES: usize = 256;

pub struct Resampler {
    /// PHASES + 1 filtres, pour interpoler entre deux phases voisines.
    table: Vec<[f32; TAPS]>,
    history: Vec<[f32; 2]>,
    pos: f64,
    step: f64,
}

impl Resampler {
    pub fn new(input_rate: f64, output_rate: f64) -> Self {
        let step = input_rate / output_rate;
        let cutoff = (1.0 / step).min(1.0) * 0.92;
        let table = (0..=PHASES)
            .map(|p| {
                let frac = p as f64 / PHASES as f64;
                let mut t = [0f32; TAPS];
                let mut sum = 0.0;
                for (i, c) in t.iter_mut().enumerate() {
                    let x = i as f64 - (TAPS / 2 - 1) as f64 - frac;
                    let sinc = if x.abs() < 1e-9 {
                        cutoff
                    } else {
                        (std::f64::consts::PI * x * cutoff).sin() / (std::f64::consts::PI * x)
                    };
                    let w = (std::f64::consts::PI * x / TAPS as f64).cos().max(0.0).powi(2);
                    *c = (sinc * w) as f32;
                    sum += sinc * w;
                }
                t.iter_mut().for_each(|c| *c /= sum as f32);
                t
            })
            .collect();
        Self { table, history: vec![[0.0; 2]; TAPS], pos: 0.0, step }
    }

    /// `speed` proche de 1 : au-dessus, on produit moins d'échantillons.
    pub fn process(&mut self, input: &[[f32; 2]], speed: f64, mut out: impl FnMut([f32; 2])) {
        self.history.extend_from_slice(input);
        let step = self.step * speed;
        while self.pos as usize + TAPS <= self.history.len() {
            let base = self.pos as usize;
            let phase = self.pos.fract() * PHASES as f64;
            let (p, f) = (phase as usize, phase.fract() as f32);
            let (a, b) = (&self.table[p], &self.table[p + 1]);
            let mut acc = [0f32; 2];
            for (i, s) in self.history[base..base + TAPS].iter().enumerate() {
                let c = a[i] + (b[i] - a[i]) * f;
                acc[0] += s[0] * c;
                acc[1] += s[1] * c;
            }
            out(acc);
            self.pos += step;
        }
        let used = (self.pos as usize).min(self.history.len());
        self.history.drain(..used);
        self.pos -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_rate_and_level() {
        let mut r = Resampler::new(131072.0, 48000.0);
        let mut out = vec![];
        for _ in 0..64 {
            r.process(&[[0.5, -0.25]; 2048], 1.0, |s| out.push(s));
        }
        assert!((out.len() as i64 - 48000).abs() < 32, "{}", out.len());
        let s = out[out.len() / 2];
        assert!((s[0] - 0.5).abs() < 1e-3 && (s[1] + 0.25).abs() < 1e-3);
    }
}
