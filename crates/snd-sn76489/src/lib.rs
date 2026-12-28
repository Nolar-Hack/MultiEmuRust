//! Générateur sonore SN76489, variante Sega (Master System, Game Gear, Mega Drive).
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

#[derive(Default)]
struct Voice {
    volume: u8,
    counter: u16,
    pitch: u16,
    output: bool,
}
persist!(Voice { volume, counter, pitch, output });

impl Voice {
    /// Vrai quand le compteur a fait un tour.
    fn tick(&mut self, reload: u16) -> bool {
        self.counter = self.counter.saturating_sub(1);
        let wrap = self.counter == 0;
        if wrap {
            self.counter = reload;
        }
        wrap
    }
}

pub struct Sn76489 {
    voices: [Voice; 4],
    noise_rate: u8,
    white: bool,
    lfsr: u16,
    flip: bool,
    latch: u8,
}
persist!(Sn76489 { voices, noise_rate, white, lfsr, flip, latch });

impl Default for Sn76489 {
    fn default() -> Self {
        let voices = std::array::from_fn(|_| Voice { volume: 15, ..Default::default() });
        Self { voices, noise_rate: 0, white: false, lfsr: 0x8000, flip: false, latch: 0 }
    }
}

/// Amplitude d'une atténuation : 2 dB par cran, silence à 15.
pub fn level(attenuation: u8) -> f32 {
    if attenuation >= 15 { 0.0 } else { 2f32.powf(attenuation as f32 / -3.0) }
}

impl Sn76489 {
    /// À appeler tous les 16 cycles d'horloge. Atténuation courante des voies
    /// carrées 1 à 3 puis du bruit.
    pub fn clock(&mut self) -> [u8; 4] {
        for v in &mut self.voices[..3] {
            if v.tick(v.pitch) {
                v.output = !v.output;
            }
        }
        let rate = [0x10, 0x20, 0x40, self.voices[2].pitch][self.noise_rate as usize];
        let n = &mut self.voices[3];
        if n.tick(rate) {
            self.flip = !self.flip;
            if self.flip {
                n.output = self.lfsr & 1 != 0;
                let bit = self.lfsr ^ if self.white { self.lfsr >> 3 } else { 0 };
                self.lfsr = self.lfsr >> 1 | bit << 15;
            }
        }
        std::array::from_fn(|i| if self.voices[i].output { self.voices[i].volume } else { 15 })
    }

    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latch = v >> 4 & 7;
        }
        let ch = (self.latch >> 1) as usize;
        if self.latch & 1 != 0 {
            // Sur cette variante, seul l'octet de sélection change le volume.
            if v & 0x80 != 0 {
                self.voices[ch].volume = v & 15;
            }
        } else if ch == 3 {
            self.noise_rate = v & 3;
            self.white = v & 4 != 0;
            self.lfsr = 0x8000;
        } else {
            let p = &mut self.voices[ch].pitch;
            *p = if v & 0x80 != 0 { *p & 0x3F0 | v as u16 & 15 } else { *p & 15 | (v as u16 & 0x3F) << 4 };
        }
    }
}
