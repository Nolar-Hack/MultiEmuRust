//! Synthétiseur FM YM2413 (OPLL) : module FM de la Master System.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;
use std::sync::LazyLock;

const LEVEL_SCALING: [i32; 16] = [0, 24, 32, 37, 40, 43, 45, 47, 48, 50, 51, 52, 53, 54, 55, 56];

/// (attaque, déclin) : seize pas de quatre bits.
const STEPS: [[u64; 2]; 17] = [
    [0x0101010101010101, 0x0101010101010101],
    [0x0101110101011101, 0x0101110101011101],
    [0x0111011101110111, 0x0111011101110111],
    [0x0111111101111111, 0x0111111101111111],
    [0x1111111111111111, 0x0101010101010101],
    [0x1121112111211121, 0x0101110101011101],
    [0x1212121212121212, 0x0111011101110111],
    [0x1222122212221222, 0x0111111101111111],
    [0x2222222222222222, 0x0101010101010101],
    [0x2242224222422242, 0x0101010111110101],
    [0x2424242424242424, 0x0101111101011111],
    [0x2444244424442444, 0x0101111111111111],
    [0x4444444444444444, 0x1111111111111111],
    [0x4484448444844484, 0x1111111122221111],
    [0x4848484848484848, 0x1111222211112222],
    [0x4888488848884888, 0x1111222222222222],
    [0x0000000000000000, 0x2222222222222222],
];

const MELODIC: [[u8; 8]; 15] = [
    [0x71, 0x61, 0x1e, 0x17, 0xd0, 0x78, 0x00, 0x17],
    [0x13, 0x41, 0x1a, 0x0d, 0xd8, 0xf7, 0x23, 0x13],
    [0x13, 0x01, 0x99, 0x00, 0xf2, 0xc4, 0x11, 0x23],
    [0x31, 0x61, 0x0e, 0x07, 0xa8, 0x64, 0x70, 0x27],
    [0x32, 0x21, 0x1e, 0x06, 0xe0, 0x76, 0x00, 0x28],
    [0x31, 0x22, 0x16, 0x05, 0xe0, 0x71, 0x00, 0x18],
    [0x21, 0x61, 0x1d, 0x07, 0x82, 0x81, 0x10, 0x07],
    [0x23, 0x21, 0x2d, 0x14, 0xa2, 0x72, 0x00, 0x07],
    [0x61, 0x61, 0x1b, 0x06, 0x64, 0x65, 0x10, 0x17],
    [0x41, 0x61, 0x0b, 0x18, 0x85, 0xf7, 0x71, 0x07],
    [0x13, 0x01, 0x83, 0x11, 0xfa, 0xe4, 0x10, 0x04],
    [0x17, 0xc1, 0x24, 0x07, 0xf8, 0xf8, 0x22, 0x12],
    [0x61, 0x50, 0x0c, 0x05, 0xc2, 0xf5, 0x20, 0x42],
    [0x01, 0x01, 0x55, 0x03, 0xc9, 0x95, 0x03, 0x02],
    [0x61, 0x41, 0x89, 0x03, 0xf1, 0xe4, 0x40, 0x13],
];
/// Instruments de la puce VRC7, cousine glissée par Konami dans une cartouche Famicom.
const VRC7: [[u8; 8]; 15] = [
    [0x03, 0x21, 0x05, 0x06, 0xe8, 0x81, 0x42, 0x27],
    [0x13, 0x41, 0x14, 0x0d, 0xd8, 0xf6, 0x23, 0x12],
    [0x11, 0x11, 0x08, 0x08, 0xfa, 0xb2, 0x20, 0x12],
    [0x31, 0x61, 0x0c, 0x07, 0xa8, 0x64, 0x61, 0x27],
    [0x32, 0x21, 0x1e, 0x06, 0xe1, 0x76, 0x01, 0x28],
    [0x02, 0x01, 0x06, 0x00, 0xa3, 0xe2, 0xf4, 0xf4],
    [0x21, 0x61, 0x1d, 0x07, 0x82, 0x81, 0x11, 0x07],
    [0x23, 0x21, 0x22, 0x17, 0xa2, 0x72, 0x01, 0x17],
    [0x35, 0x11, 0x25, 0x00, 0x40, 0x73, 0x72, 0x01],
    [0xb5, 0x01, 0x0f, 0x0f, 0xa8, 0xa5, 0x51, 0x02],
    [0x17, 0xc1, 0x24, 0x07, 0xf8, 0xf8, 0x22, 0x12],
    [0x71, 0x23, 0x11, 0x06, 0x65, 0x74, 0x18, 0x16],
    [0x01, 0x02, 0xd3, 0x05, 0xc9, 0x95, 0x03, 0x02],
    [0x61, 0x63, 0x0c, 0x00, 0x94, 0xc0, 0x33, 0xf6],
    [0x21, 0x72, 0x0d, 0x00, 0xc1, 0xd5, 0x56, 0x06],
];
const RHYTHM: [[u8; 8]; 3] = [
    [0x01, 0x01, 0x18, 0x0f, 0xdf, 0xf8, 0x6a, 0x6d],
    [0x01, 0x01, 0x00, 0x00, 0xc8, 0xd8, 0xa7, 0x48],
    [0x05, 0x01, 0x00, 0x00, 0xf8, 0xaa, 0x59, 0x55],
];

struct Tables { sin: [u32; 1024], exp: [i32; 512] }
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mut t = Tables { sin: [0; 1024], exp: [0; 512] };
    for x in 0..256 {
        let y = ((2 * x + 1) as f64 * std::f64::consts::PI / 1024.0).sin();
        let z = (-256.0 * y.log2() + 0.5) as u32;
        let s = (1024.0 * 2f64.powf((255 - x) as f64 / 256.0) + 0.5) as i32;
        (t.sin[x], t.sin[0x1FF - x]) = (z * 2 + 1, z * 2 + 1);
        (t.sin[0x200 + x], t.sin[0x3FF - x]) = (z * 2, z * 2);
        (t.exp[x * 2 + 1], t.exp[x * 2]) = (s, !s);
    }
    t
});

const TRIGGER: u8 = 0;
const ATTACK: u8 = 1;
const DECAY: u8 = 2;
const SUSTAIN: u8 = 3;
const RELEASE: u8 = 4;

#[derive(Clone, Default)]
struct Operator {
    key_on: bool, sustain_on: bool,
    multiple: u8, scale_rate: bool, sustainable: bool, vibrato: bool, tremolo: bool,
    scale_level: u8, waveform: bool,
    attack: u8, decay: u8, sustain: u8, release: u8,
    total_level: u8, audible: bool,
    state: u8, rate: u8, divider: u8, sequence: u64, envelope: u8, level: u8,
    fnumber: u16, block: u8, pitch: [u32; 8], phase: u32,
    output: i32, prior: i32,
}
persist!(Operator {
    key_on, sustain_on, multiple, scale_rate, sustainable, vibrato, tremolo, scale_level, waveform, attack, decay,
    sustain, release, total_level, audible, state, rate, divider, sequence, envelope, level, fnumber, block, pitch,
    phase, output, prior,
});

impl Operator {
    fn base_rate(&self) -> u8 {
        match self.state {
            TRIGGER => 13,
            ATTACK => self.attack,
            DECAY => self.decay,
            SUSTAIN => if self.sustainable { 0 } else { self.release },
            _ if !self.audible => 0,
            _ if self.sustain_on => 5,
            _ => if self.sustainable { self.release } else { 7 },
        }
    }

    fn enter(&mut self, state: u8) {
        self.state = state;
        self.update();
    }

    fn update(&mut self) {
        let base = self.base_rate();
        let ksr = (2 * self.block + (self.fnumber >> 8) as u8) >> if self.scale_rate { 0 } else { 2 };
        self.rate = if base != 0 { (4 * base + ksr).min(60) } else { 0 };
        self.divider = 13u8.saturating_sub(self.rate / 4).max(if self.state == ATTACK { 2 } else { 0 });
        let i = if self.rate < 48 { self.rate % 4 } else { self.rate - 44 };
        self.sequence = STEPS[i as usize][(self.state != ATTACK) as usize];

        let ksl = LEVEL_SCALING[(self.fnumber >> 5) as usize] + 8 * self.block as i32 - 56;
        let ksl = if self.scale_level != 0 { ksl.max(0) >> (3 - self.scale_level) } else { 0 };
        self.level = (self.total_level as i32 + ksl) as u8 & 0x7F;

        let f = (self.fnumber >> 6) as i32;
        let lfo = [0, -(f / 2), -f, -(f / 2), 0, f / 2, f, f / 2];
        // 14, 13 et 11 n'existent pas dans la puce : 15, 12 et 10 les remplacent.
        let m = match self.multiple { 0 => 1, 14 => 30, 13 => 24, 11 => 20, m => 2 * m as i32 };
        self.pitch = lfo.map(|l| (((self.fnumber as i32 + l) * m / 2) << self.block) as u32 & 0x7FFFF);
    }

    fn start(&mut self, hard: bool) {
        self.enter(ATTACK);
        if self.rate >= 60 {
            self.enter(DECAY);
            self.envelope = 0;
        }
        if hard {
            self.phase = 0;
        }
    }

    fn synchronize(&mut self, hard: bool, mut modulator: Option<&mut Operator>) {
        if self.state == TRIGGER && self.envelope >> 2 == 31 {
            self.start(hard);
            if let Some(m) = &mut modulator {
                m.start(hard);
            }
        }
        if self.state == ATTACK && self.envelope == 0 {
            self.enter(DECAY);
        }
        if self.state == DECAY && self.envelope >= self.sustain << 3 {
            self.enter(SUSTAIN);
        }
        if let Some(m) = modulator {
            m.synchronize(hard, None);
        }
    }

    fn trigger(&mut self, key: bool, sustain: bool) {
        self.sustain_on = sustain;
        if self.key_on != key {
            self.key_on = key;
            self.enter(if key { TRIGGER } else { RELEASE });
        }
    }

    fn clock(&mut self, clock: u32, offset: i32, modulation: i32) -> i32 {
        let t = &*TABLES;
        let mut y = t.sin[(offset + modulation) as usize & 0x3FF];
        if self.waveform && y & 1 == 0 {
            y = t.sin[0];
        }
        let w = if self.tremolo { clock / 64 % 210 } else { 0 };
        let lfo = if w < 105 { w } else { 210 - w } >> 3;
        y = (y + ((self.envelope as u32) << 5) + ((self.level as u32) << 6) + (lfo << 5)) & 0x3FFF;
        self.prior = self.output;
        self.output = t.exp[y as usize & 0x1FF] >> (y >> 9);
        let step = if self.vibrato { clock / 1024 % 8 } else { 0 };
        self.phase = (self.phase + self.pitch[step as usize]) & 0x7FFFF;
        let mut low = clock & ((1 << self.divider) - 1);
        if self.state == ATTACK {
            low &= !3;
        }
        if self.rate != 0 && low == 0 {
            let at = clock >> self.divider & 15;
            let mut step = (self.sequence >> (60 - 4 * at) & 15) as i32;
            if self.state == ATTACK {
                step = !(self.envelope as i32) * step >> 4;
            }
            self.envelope = (self.envelope as i32 + step).clamp(0, 0x7F) as u8;
        }
        self.output
    }
}

#[derive(Clone, Default)]
struct Voice {
    tone: u8, fnumber: u16, block: u8, level: u8, feedback: u8,
    modulator: Operator, carrier: Operator,
}
persist!(Voice { tone, fnumber, block, level, feedback, modulator, carrier });

impl Voice {
    fn load(&mut self, d: &[u8; 8]) {
        let (m, c) = (&mut self.modulator, &mut self.carrier);
        for (o, v) in [(&mut *m, d[0]), (&mut *c, d[1])] {
            (o.multiple, o.scale_rate, o.sustainable) = (v & 15, v & 0x10 != 0, v & 0x20 != 0);
            (o.vibrato, o.tremolo) = (v & 0x40 != 0, v & 0x80 != 0);
        }
        let swapped = |v: u8| v >> 5 & 2 | v >> 7;
        (m.total_level, m.scale_level) = (d[2] & 63, swapped(d[2]));
        self.feedback = d[3] & 7;
        (m.waveform, c.waveform, c.scale_level) = (d[3] & 8 != 0, d[3] & 16 != 0, swapped(d[3]));
        for (o, a, b) in [(m, d[4], d[6]), (c, d[5], d[7])] {
            (o.decay, o.attack, o.release, o.sustain) = (a & 15, a >> 4, b & 15, b >> 4);
        }
        self.update();
    }

    fn update(&mut self) {
        let (m, c) = (&mut self.modulator, &mut self.carrier);
        for o in [&mut *m, &mut *c] {
            (o.block, o.fnumber) = (self.block, self.fnumber);
        }
        if m.audible {
            m.total_level = self.tone << 2;
        }
        c.total_level = self.level << 2;
        m.update();
        c.update();
    }

    fn clock(&mut self, clock: u32) -> i32 {
        let m = &mut self.modulator;
        let input = if self.feedback != 0 { (m.output + m.prior) >> (8 - self.feedback) } else { 0 };
        m.clock(clock, (m.phase >> 9) as i32, input);
        let modulation = m.output << 1;
        let out = self.carrier.clock(clock, (self.carrier.phase >> 9) as i32, modulation);
        self.carrier.synchronize(true, Some(&mut self.modulator));
        out & MASK
    }
}

/// Le convertisseur n'a que neuf bits.
const MASK: i32 = !7;

pub struct Ym2413 {
    voices: [Voice; 9],
    custom: [u8; 8],
    clock: u32,
    address: u8,
    rhythm: bool,
    noise: u32,
    vrc7: bool,
}
persist!(Ym2413 { voices, custom, clock, address, rhythm, noise });

impl Default for Ym2413 {
    fn default() -> Self {
        let op = Operator { state: RELEASE, envelope: 0x7F, ..Default::default() };
        let voice = Voice { modulator: op.clone(), carrier: op, ..Default::default() };
        let mut c = Self {
            voices: std::array::from_fn(|_| voice.clone()), custom: [0; 8], clock: 0, address: 0, rhythm: false, noise: 1, vrc7: false,
        };
        (0..9).for_each(|i| c.reload(i));
        c
    }
}

impl Ym2413 {
    pub fn vrc7() -> Self {
        let mut c = Self { vrc7: true, ..Self::default() };
        (0..9).for_each(|i| c.reload(i));
        c
    }

    fn reload(&mut self, i: usize) {
        let v = &mut self.voices[i];
        v.modulator.audible = self.rhythm && i > 6;
        v.carrier.audible = true;
        if self.rhythm && i >= 6 {
            v.load(&RHYTHM[i - 6]);
        } else if v.tone != 0 {
            v.load(&if self.vrc7 { VRC7 } else { MELODIC }[v.tone as usize - 1]);
        } else {
            v.load(&self.custom);
        }
    }

    pub fn address(&mut self, v: u8) {
        self.address = v;
    }

    pub fn write(&mut self, d: u8) {
        let i = (self.address & 15) as usize % 9;
        let v = &mut self.voices[i];
        match self.address {
            0..=7 => {
                self.custom[self.address as usize] = d;
                for n in 0..9 {
                    if self.voices[n].tone == 0 {
                        self.reload(n);
                    }
                }
            }
            0x0E => {
                if self.rhythm != (d & 0x20 != 0) {
                    self.rhythm = !self.rhythm;
                    (0..9).for_each(|n| self.reload(n));
                }
                if self.rhythm {
                    let on = |b: u8| d >> b & 1 != 0;
                    self.voices[7].modulator.trigger(on(0), false);
                    self.voices[8].carrier.trigger(on(1), false);
                    self.voices[8].modulator.trigger(on(2), false);
                    self.voices[7].carrier.trigger(on(3), false);
                    self.voices[6].carrier.trigger(on(4), false);
                }
            }
            0x10..=0x1F => {
                v.fnumber = v.fnumber & 0x100 | d as u16;
                v.update();
            }
            0x20..=0x2F => {
                v.fnumber = v.fnumber & 0xFF | (d as u16 & 1) << 8;
                v.block = d >> 1 & 7;
                v.update();
                v.carrier.trigger(d & 0x10 != 0, d & 0x20 != 0);
            }
            0x30..=0x3F => {
                (v.level, v.tone) = (d & 15, d >> 4);
                if self.rhythm && i >= 6 {
                    v.update();
                } else {
                    self.reload(i);
                }
            }
            _ => {}
        }
    }

    /// À appeler tous les 72 cycles d'horloge : (mélodie, percussions).
    pub fn clock(&mut self) -> [f32; 2] {
        let (clock, mut rhythm) = (self.clock, 0);
        let melodic = if self.rhythm { 6 } else { 9 };
        let melody: i32 = self.voices[..melodic].iter_mut().map(|v| v.clock(clock)).sum();
        if self.rhythm {
            let [.., bass, seven, eight] = &mut self.voices;
            let (hihat, snare) = (&mut seven.modulator, &mut seven.carrier);
            let (tomtom, cymbal) = (&mut eight.modulator, &mut eight.carrier);
            let noise = self.noise & 1;
            let (h, c) = (hihat.phase, cymbal.phase);
            let m = (h >> 16 ^ h >> 11 | h >> 12 | c >> 14 | c >> 12) & 1;
            rhythm += bass.clock(clock);
            rhythm += hihat.clock(clock, (m << 9 | if m ^ noise != 0 { 52 } else { 208 }) as i32, 0) & MASK;
            rhythm += tomtom.clock(clock, (tomtom.phase >> 9) as i32, 0) & MASK;
            rhythm += snare.clock(clock, (1 << ((snare.phase >> 17 & 1) + 8) ^ noise << 8) as i32, 0) & MASK;
            rhythm += cymbal.clock(clock, (m << 9 | 256) as i32, 0) & MASK;
            hihat.synchronize(false, None);
            snare.synchronize(true, None);
            tomtom.synchronize(true, None);
            cymbal.synchronize(false, None);
        }
        self.noise = self.noise >> 1 ^ (self.noise & 1) * (1 << 22 | 1 << 8 | 1 << 7 | 1);
        self.clock = (self.clock + 1) % (210 << 12);
        [melody as f32 / 8192.0, 2.0 * rhythm as f32 / 8192.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(chip: &mut Ym2413, regs: &[(u8, u8)], n: usize) -> Vec<f32> {
        for (a, d) in regs {
            chip.address(*a);
            chip.write(*d);
        }
        (0..n).map(|_| chip.clock().iter().sum()).collect()
    }

    /// La hauteur attendue vient de la fiche technique : f = fnumber × 49716 / 2^(19 - bloc).
    #[test]
    fn note_has_the_documented_pitch() {
        let mut c = Ym2413::default();
        assert!(play(&mut c, &[], 1000).iter().all(|s| s.abs() < 0.01));
        // Flûte, 440 Hz : fnumber 290, bloc 4.
        let out = play(&mut c, &[(0x30, 0x40), (0x10, 0x22), (0x20, 0x19)], 49716);
        let tail = &out[20000..];
        let rising = tail.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
        let hz = rising * 49716.0 / tail.len() as f64;
        assert!((430.0..450.0).contains(&hz), "{hz}");
        let end = play(&mut c, &[(0x20, 0x09)], 49716);
        assert!(end[49000..].iter().all(|s| s.abs() < 0.01));
    }

    #[test]
    fn drums_sound_then_fade() {
        for drum in 0..5 {
            let mut c = Ym2413::default();
            let out = play(&mut c, &[(0x16, 0x20), (0x17, 0x50), (0x18, 0xC0), (0x26, 5), (0x27, 5), (0x28, 1), (0x0E, 0x20), (0x0E, 0x20 | 1 << drum)], 100_000);
            assert!(out[..5000].iter().any(|s| s.abs() > 0.05), "percussion {drum}");
            assert!(out[99_000..].iter().all(|s| s.abs() < 0.02), "percussion {drum}");
        }
    }
}
