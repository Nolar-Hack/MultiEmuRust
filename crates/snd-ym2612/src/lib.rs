//! Puce sonore FM Yamaha YM2612 (Mega Drive).
//!
//! Adapté en Rust d'ares (auteur : Talarubi, voir `THIRD-PARTY.md`).

use emu_core::persist;
use std::sync::LazyLock;

#[derive(Default)]
struct Timer {
    enable: bool,
    latch: bool,
    irq: bool,
    line: bool,
    period: u16,
    counter: u16,
    divider: u8,
}
persist!(Timer { enable, latch, irq, line, period, counter, divider });

const ATTACK: u8 = 0;
const DECAY: u8 = 1;
const SUSTAIN: u8 = 2;
const RELEASE: u8 = 3;

#[derive(Default, Clone)]
struct Operator {
    key_on: bool,
    key_line: bool,
    tremolo: bool,
    key_scale: u32,
    detune: u8,
    multiple: u8,
    total_level: u32,
    /// Atténuation finale, en unités de la table logarithmique.
    level: u32,
    output: i32,
    prior: i32,
    prior_buffer: i32,
    pitch: u32,
    pitch_reload: u32,
    pitch_latch: u32,
    octave: u32,
    octave_reload: u32,
    octave_latch: u32,
    phase: u32,
    delta: u32,
    state: u8,
    rate: u32,
    divider: u32,
    steps: u32,
    envelope: u32,
    rate_scaling: u32,
    /// Vitesses d'attaque, de chute, de maintien et de relâchement.
    rates: [u32; 4],
    sustain_level: u32,
    ssg: bool,
    ssg_attack: bool,
    ssg_alternate: bool,
    ssg_hold: bool,
    ssg_invert: bool,
}
persist!(Operator {
    key_on, key_line, tremolo, key_scale, detune, multiple, total_level, level, output, prior, prior_buffer, pitch,
    pitch_reload, pitch_latch, octave, octave_reload, octave_latch, phase, delta, state, rate, divider, steps,
    envelope, rate_scaling, rates, sustain_level, ssg, ssg_attack, ssg_alternate, ssg_hold, ssg_invert,
});

#[derive(Clone)]
struct Channel {
    left: bool,
    right: bool,
    algorithm: u8,
    feedback: u8,
    vibrato: u8,
    tremolo: u8,
    /// Une hauteur par opérateur : troisième voie seulement.
    split: bool,
    ops: [Operator; 4],
}
persist!(Channel { left, right, algorithm, feedback, vibrato, tremolo, split, ops });

pub struct Ym2612 {
    address: u16,
    lfo_enable: bool,
    lfo_rate: u8,
    lfo_clock: u32,
    lfo_divider: u32,
    dac_enable: bool,
    dac_sample: u8,
    env_clock: u32,
    env_divider: u8,
    timer_a: Timer,
    timer_b: Timer,
    channels: [Channel; 6],
    /// Volume de chaque voie, puis du canal d'échantillons.
    pub volumes: [f32; 7],
    /// Imite la distorsion du convertisseur des premières consoles.
    pub ladder: bool,
}
persist!(Ym2612 {
    address, lfo_enable, lfo_rate, lfo_clock, lfo_divider, dac_enable, dac_sample, env_clock, env_divider, timer_a,
    timer_b, channels,
});

struct Tables {
    sine: [u16; 0x400],
    pow2: [i32; 0x200],
}
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let (mut sine, mut pow2) = ([0; 0x400], [0; 0x200]);
    for x in 0..0x100 {
        let angle = (2 * x + 1) as f64 * std::f64::consts::PI / 1024.0;
        let y = (-256.0 * angle.sin().log2() + 0.5) as u16;
        // Bit 0 : signe.
        (sine[x], sine[0x1FF - x]) = (y << 1, y << 1);
        (sine[0x200 + x], sine[0x3FF - x]) = (y << 1 | 1, y << 1 | 1);
        let z = (1024.0 * 2f64.powf((0xFF - x) as f64 / 256.0) + 0.5) as i32;
        (pow2[x << 1], pow2[x << 1 | 1]) = (z, !z);
    }
    Tables { sine, pow2 }
});

const LFO_DIVIDERS: [u32; 8] = [108, 77, 71, 67, 62, 44, 8, 5];
const VIBRATOS: [[u8; 16]; 8] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 2, 2, 2, 2, 1, 1, 1, 0, 0, 0],
    [0, 0, 1, 1, 2, 2, 3, 3, 3, 3, 2, 2, 1, 1, 0, 0],
    [0, 0, 1, 2, 2, 2, 3, 4, 4, 3, 2, 2, 2, 1, 0, 0],
    [0, 0, 2, 3, 4, 4, 5, 6, 6, 5, 4, 4, 3, 2, 0, 0],
    [0, 0, 4, 6, 8, 8, 10, 12, 12, 10, 8, 8, 6, 4, 0, 0],
    [0, 0, 8, 12, 16, 16, 20, 24, 24, 20, 16, 16, 12, 8, 0, 0],
];
const TREMOLOS: [u8; 4] = [7, 3, 1, 0];
const DETUNES: [[u8; 8]; 3] = [[5, 6, 6, 7, 8, 8, 9, 10], [11, 12, 13, 14, 16, 17, 18, 20], [16, 17, 19, 20, 22, 24, 26, 28]];
const SLOW: [u32; 4] = [0x0101_0101, 0x0101_1101, 0x0111_0111, 0x0111_1111];

/// Diviseur et pas de l'enveloppe pour une vitesse de 0 à 63.
fn envelope_rate(rate: u32) -> (u32, u32) {
    let steps = match rate >> 2 {
        0 => [0, 0, 0x0101_0101, 0x0101_0101],
        1 => [0x0101_0101, 0x0101_0101, 0x0111_0111, 0x0111_0111],
        12 => [0x1111_1111, 0x1112_1112, 0x1212_1212, 0x1222_1222],
        13 => [0x2222_2222, 0x2224_2224, 0x2424_2424, 0x2444_2444],
        14 => [0x4444_4444, 0x4448_4448, 0x4848_4848, 0x4888_4888],
        15 => [0x8888_8888; 4],
        _ => SLOW,
    };
    (11u32.saturating_sub(rate >> 2), steps[rate as usize & 3])
}

impl Operator {
    fn power() -> Self {
        Self { state: RELEASE, divider: 11, envelope: 0x3FF, level: 0x1FFF, rates: [0, 0, 0, 1], ..Self::default() }
    }

    fn attack(&mut self) {
        self.state = ATTACK;
        self.update_envelope();
        if self.rate >= 62 {
            self.envelope = 0;
        }
    }
    fn update_key(&mut self) {
        if self.key_on == self.key_line {
            return;
        }
        self.key_on = self.key_line;
        if self.key_on {
            (self.phase, self.ssg_invert) = (0, false);
            self.attack();
        } else {
            self.state = RELEASE;
            self.update_envelope();
            if self.ssg && self.ssg_attack != self.ssg_invert {
                self.envelope = 0x200u32.wrapping_sub(self.envelope) & 0x3FF;
            }
        }
    }

    fn run_envelope(&mut self, clock: u32) -> bool {
        if clock & ((1 << self.divider) - 1) != 0 {
            return false;
        }
        if self.state == ATTACK && self.envelope == 0 {
            self.state = DECAY;
            self.update_envelope();
        }
        let sustain = if self.sustain_level < 15 { self.sustain_level << 5 } else { 0x1F << 5 };
        if self.state == DECAY && self.envelope >= sustain {
            self.state = SUSTAIN;
            self.update_envelope();
        }
        let value = clock >> self.divider;
        let mut step = self.steps >> ((!value & 7) << 2) & 0xF;
        if self.state == ATTACK {
            if self.rate < 62 {
                self.envelope = (self.envelope as i32 + (!(self.envelope as i32) * step as i32 >> 4)) as u32 & 0x3FF;
            }
        } else {
            if self.ssg {
                step = if self.envelope < 0x200 { step << 2 } else { 0 };
            }
            self.envelope = (self.envelope + step).min(0x3FF);
        }
        true
    }

    /// Avance l'onde. Vrai si l'atténuation doit être recalculée.
    fn run_phase(&mut self) -> bool {
        let keyed = self.key_on != self.key_line;
        self.update_key();
        self.phase = (self.phase + self.delta) & 0xF_FFFF;
        if !(self.ssg && self.envelope >= 0x200) {
            return keyed;
        }
        if !self.ssg_hold && !self.ssg_alternate {
            self.phase = 0;
        }
        if !(self.ssg_hold && self.ssg_invert) {
            self.ssg_invert ^= self.ssg_alternate;
        }
        if self.state != ATTACK {
            if self.state != RELEASE && !self.ssg_hold {
                self.attack();
            } else if self.state == RELEASE || self.ssg_hold && self.ssg_attack == self.ssg_invert {
                self.envelope = 0x3FF;
            }
        }
        true
    }

    fn update_envelope(&mut self) {
        let mut rate = self.rates[self.state as usize] << 1;
        if rate > 0 {
            rate += self.key_scale >> (3 - self.rate_scaling);
        }
        self.rate = rate.min(63);
        (self.divider, self.steps) = envelope_rate(self.rate);
    }

    fn update_phase(&mut self, lfo: u32, vibrato: u8) {
        let tuning = match self.detune & 3 {
            0 => 0,
            d => DETUNES[d as usize - 1][self.key_scale as usize & 7] as u32 >> (3 - (self.key_scale >> 3)),
        };
        let lfo = lfo >> 2 & 0x1F;
        let mut pm = (self.pitch * VIBRATOS[vibrato as usize][lfo as usize & 15] as u32 >> 9) as i32;
        if lfo > 15 {
            pm = -pm;
        }
        let delta = ((self.pitch as i32 + pm) << 6 >> (7 - self.octave)) as u32 & 0xF_FFFF;
        let delta = if self.detune & 4 == 0 { delta + tuning } else { delta.wrapping_sub(tuning) } & 0x1_FFFF;
        self.delta = if self.multiple > 0 { delta * self.multiple as u32 } else { delta >> 1 } & 0xF_FFFF;
    }

    fn update_level(&mut self, lfo: u32, tremolo: u8) {
        let lfo = if lfo & 0x40 != 0 { lfo } else { !lfo } & 0x3F;
        let depth = TREMOLOS[if self.tremolo { tremolo as usize } else { 0 }];
        let invert = self.ssg_attack != self.ssg_invert && self.state != RELEASE;
        let value = if self.ssg && invert { 0x200u32.wrapping_sub(self.envelope) & 0x3FF } else { self.envelope };
        self.level = ((self.total_level << 3) + value + (lfo << 1 >> depth)) << 3;
    }

    fn wave(&self, t: &Tables, modulation: i32) -> i32 {
        let x = (modulation >> 1) as u32;
        let y = t.sine[(x.wrapping_add(self.phase >> 10) & 0x3FF) as usize] as u32 + self.level;
        // Sous -78 dB, plus rien.
        if y < 0x1A00 { t.pow2[y as usize & 0x1FF] << 2 >> (y >> 9) } else { 0 }
    }
}

impl Channel {
    fn power() -> Self {
        let mut c = Self {
            left: true, right: true, algorithm: 0, feedback: 0, vibrato: 0, tremolo: 0, split: false,
            ops: std::array::from_fn(|_| Operator::power()),
        };
        (0..4).for_each(|i| c.update_pitch(i, 0));
        c.ops.iter_mut().for_each(|o| o.update_level(0, 0));
        c
    }
    fn update_pitch(&mut self, i: usize, lfo: u32) {
        let from = &self.ops[if self.split { i } else { 3 }];
        let (pitch, octave) = (from.pitch_reload, from.octave_reload);
        let o = &mut self.ops[i];
        (o.pitch, o.octave) = (pitch, octave);
        o.key_scale = (octave << 2) + ((pitch.clamp(0x300, 0x4FF) - 0x300) >> 7);
        o.update_phase(lfo, self.vibrato);
        o.update_envelope();
    }

    fn clock(&mut self, t: &Tables, lfo: u32, envelope: Option<u32>) -> i32 {
        let ops = &mut self.ops;
        ops[0].prior_buffer = ops[0].prior;
        for o in ops.iter_mut() {
            o.prior = o.output;
            let mut stale = o.run_phase();
            if let Some(c) = envelope {
                stale |= o.run_envelope(c);
            }
            if stale {
                o.update_level(lfo, self.tremolo);
            }
        }
        let feedback = if self.feedback > 0 { (ops[0].prior + ops[0].prior_buffer) >> (9 - self.feedback) & !1 } else { 0 };
        ops[0].output = ops[0].wave(t, feedback);

        // Les opérateurs passent dans l'ordre 0, 2, 1, 3 : une sortie toute
        // fraîche n'est pas encore visible du suivant.
        let old = |o: &[Operator; 4], n: usize| o[n].prior & !1;
        let new = |o: &[Operator; 4], n: usize| o[n].output & !1;
        let m1 = if matches!(self.algorithm, 1 | 2 | 7) { 0 } else { new(ops, 0) };
        ops[1].output = ops[1].wave(t, m1);
        let m2 = match self.algorithm {
            0 | 2 => old(ops, 1),
            1 => old(ops, 0) + old(ops, 1),
            5 => old(ops, 0),
            _ => 0,
        };
        ops[2].output = ops[2].wave(t, m2);
        let m3 = match self.algorithm {
            0 | 1 | 4 => new(ops, 2),
            2 => new(ops, 0) + new(ops, 2),
            3 => old(ops, 1) + new(ops, 2),
            5 => new(ops, 0),
            _ => 0,
        };
        ops[3].output = ops[3].wave(t, m3);
        let first = match self.algorithm { 0..=3 => 3, 4 => 1, 5 | 6 => 1, _ => 0 };
        let sum: i32 = (first..4).filter(|n| self.algorithm != 4 || *n != 2).map(|n| ops[n].output & !31).sum();
        sum.clamp(-0x2000, 0x1FFF) & !31
    }
}

impl Default for Ym2612 {
    fn default() -> Self {
        Self {
            address: 0, lfo_enable: false, lfo_rate: 0, lfo_clock: 0, lfo_divider: 0, dac_enable: false, dac_sample: 0x80,
            env_clock: 0, env_divider: 0, timer_a: Timer::default(), timer_b: Timer::default(),
            channels: std::array::from_fn(|_| Channel::power()), volumes: [1.0; 7], ladder: true,
        }
    }
}

impl Ym2612 {
    pub fn reset(&mut self) {
        *self = Self { volumes: self.volumes, ladder: self.ladder, ..Self::default() };
    }

    pub fn status(&self) -> u8 {
        self.timer_a.line as u8 | (self.timer_b.line as u8) << 1
    }

    /// Un échantillon stéréo, tous les 144 cycles de la puce.
    pub fn clock(&mut self) -> [f32; 2] {
        let a = &mut self.timer_a;
        a.counter = (a.counter + 1) & 0x3FF;
        a.line |= a.counter == 0 && a.irq && a.latch;
        if !a.latch && a.enable || a.counter == 0 {
            a.counter = a.period;
        }
        a.latch = a.enable;
        let b = &mut self.timer_b;
        b.divider = (b.divider + 1) & 15;
        if b.divider == 0 {
            b.counter = (b.counter + 1) & 0xFF;
            b.line |= b.counter == 0 && b.irq && b.latch;
        }
        if !b.latch && b.enable || b.counter == 0 && b.divider == 0 {
            b.counter = b.period;
        }
        b.latch = b.enable;

        self.env_divider += 1;
        let mut envelope = None;
        if self.env_divider == 3 {
            self.env_divider = 0;
            // Compteur de 12 bits qui saute le zéro.
            self.env_clock = if self.env_clock == 0xFFF { 1 } else { self.env_clock + 1 };
            envelope = Some(self.env_clock);
        }
        if self.lfo_enable {
            self.lfo_divider += 1;
            if self.lfo_divider >= LFO_DIVIDERS[self.lfo_rate as usize] {
                self.lfo_divider = 0;
                self.lfo_clock = self.lfo_clock.wrapping_add(1);
                for c in &mut self.channels {
                    for o in &mut c.ops {
                        o.update_phase(self.lfo_clock, c.vibrato);
                        o.update_level(self.lfo_clock, c.tremolo);
                    }
                }
            }
        }

        let t = &*TABLES;
        let mut out = [0.0; 2];
        for (i, c) in self.channels.iter_mut().enumerate() {
            let mut v = c.clock(t, self.lfo_clock, envelope);
            let mut volume = self.volumes[i];
            if i == 5 && self.dac_enable {
                v = (self.dac_sample as i32 - 0x80) << 6;
                volume = self.volumes[6];
            }
            for (o, on) in out.iter_mut().zip([c.left, c.right]) {
                let s = if !self.ladder {
                    if on { v } else { 0 }
                } else if v < 0 {
                    (if on { v + 32 } else { 0 }) - 128
                } else {
                    (if on { v } else { 0 }) + 128
                };
                *o += s as f32 * volume;
            }
        }
        out.map(|v| v.clamp(-32768.0, 32767.0) / 32768.0)
    }

    /// `high` : deuxième moitié des registres, voies 4 à 6.
    pub fn set_address(&mut self, high: bool, v: u8) {
        self.address = (high as u16) << 8 | v as u16;
    }

    pub fn write(&mut self, v: u8) {
        let lfo = self.lfo_clock;
        match self.address {
            0x22 => {
                (self.lfo_rate, self.lfo_enable) = (v & 7, v & 8 != 0);
                if !self.lfo_enable {
                    (self.lfo_clock, self.lfo_divider) = (0, 0);
                }
            }
            0x24 => self.timer_a.period = self.timer_a.period & 3 | (v as u16) << 2,
            0x25 => self.timer_a.period = self.timer_a.period & !3 | v as u16 & 3,
            0x26 => {
                self.timer_b.period = v as u16;
                if !self.timer_b.enable {
                    self.timer_b.divider = 0;
                }
            }
            0x27 => {
                (self.timer_a.enable, self.timer_b.enable) = (v & 1 != 0, v & 2 != 0);
                (self.timer_a.irq, self.timer_b.irq) = (v & 4 != 0, v & 8 != 0);
                self.timer_a.line &= v & 0x10 == 0;
                self.timer_b.line &= v & 0x20 == 0;
                self.channels[2].split = v & 0xC0 != 0;
                (0..4).for_each(|i| self.channels[2].update_pitch(i, lfo));
            }
            0x28 if v & 3 != 3 => {
                let c = (v & 3) + if v & 4 != 0 { 3 } else { 0 };
                for (i, o) in self.channels[c as usize].ops.iter_mut().enumerate() {
                    o.key_line = v >> (4 + i) & 1 != 0;
                }
            }
            0x2A => self.dac_sample = v,
            0x2B => self.dac_enable = v & 0x80 != 0,
            _ => {}
        }
        let low = self.address as u8;
        if low & 3 == 3 || low < 0x30 {
            return;
        }
        let voice = (self.address >> 8 & 1) as usize * 3 + (low & 3) as usize;
        // Les registres rangent les opérateurs dans l'ordre 0, 2, 1, 3.
        let index = [0, 2, 1, 3][low as usize >> 2 & 3];
        let c = &mut self.channels[voice];
        let (vibrato, tremolo) = (c.vibrato, c.tremolo);
        let o = &mut c.ops[index];
        match low & 0xF0 {
            0x30 => {
                (o.multiple, o.detune) = (v & 15, v >> 4 & 7);
                o.update_phase(lfo, vibrato);
            }
            0x40 => {
                o.total_level = v as u32 & 0x7F;
                o.update_level(lfo, tremolo);
            }
            0x50 => {
                (o.rates[0], o.rate_scaling) = (v as u32 & 31, v as u32 >> 6);
                o.update_envelope();
                o.update_phase(lfo, vibrato);
            }
            0x60 => {
                (o.rates[1], o.tremolo) = (v as u32 & 31, v & 0x80 != 0);
                o.update_envelope();
                o.update_level(lfo, tremolo);
            }
            0x70 => {
                o.rates[2] = v as u32 & 31;
                o.update_envelope();
            }
            0x80 => {
                (o.rates[3], o.sustain_level) = ((v as u32 & 15) << 1 | 1, v as u32 >> 4);
                o.update_envelope();
            }
            0x90 => {
                o.ssg = v & 8 != 0;
                o.ssg_hold = o.ssg && v & 1 != 0;
                o.ssg_alternate = o.ssg && v & 2 != 0;
                o.ssg_attack = o.ssg && v & 4 != 0;
                o.update_level(lfo, tremolo);
            }
            _ => {}
        }
        match low & 0xFC {
            0xA0 => {
                let o = &mut c.ops[3];
                (o.pitch_reload, o.octave_reload) = (o.pitch_latch | v as u32, o.octave_latch);
                (0..4).for_each(|i| c.update_pitch(i, lfo));
            }
            0xA4 => {
                let o = &mut c.ops[3];
                (o.pitch_latch, o.octave_latch) = ((v as u32 & 7) << 8, v as u32 >> 3 & 7);
            }
            0xA8 | 0xAC => {
                let index = [2, 0, 1][low as usize & 3];
                let c = &mut self.channels[2];
                let o = &mut c.ops[index];
                if low & 4 != 0 {
                    (o.pitch_latch, o.octave_latch) = ((v as u32 & 7) << 8, v as u32 >> 3 & 7);
                } else {
                    (o.pitch_reload, o.octave_reload) = (o.pitch_latch | v as u32, o.octave_latch);
                    c.update_pitch(index, lfo);
                }
            }
            0xB0 => (c.algorithm, c.feedback) = (v & 7, v >> 3 & 7),
            0xB4 => {
                (c.vibrato, c.tremolo, c.right, c.left) = (v & 7, v >> 4 & 3, v & 0x40 != 0, v & 0x80 != 0);
                let (vibrato, tremolo) = (c.vibrato, c.tremolo);
                for o in &mut c.ops {
                    o.update_level(lfo, tremolo);
                    o.update_phase(lfo, vibrato);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_sounds_at_its_pitch_then_stops() {
        let mut y = Ym2612 { ladder: false, ..Default::default() };
        let set = |y: &mut Ym2612, r: u8, v: u8| {
            y.set_address(false, r);
            y.write(v);
        };
        // Sinus pur : seul le quatrième opérateur s'entend.
        for (r, v) in [(0xB0, 7), (0xB4, 0xC0), (0x3C, 1), (0x40, 127), (0x44, 127), (0x48, 127), (0x4C, 0), (0x5C, 31), (0x8C, 15), (0xA4, 4 << 3 | 4), (0xA0, 0x3D), (0x28, 0xF0)] {
            set(&mut y, r, v);
        }
        let run = |y: &mut Ym2612| {
            let s: Vec<f32> = (0..53267).map(|_| y.clock()[0]).collect();
            let up = s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            (up, s.iter().fold(0f32, |m, v| m.max(v.abs())))
        };
        let (up, peak) = run(&mut y);
        assert!((438..=443).contains(&up), "la du diapason : {up}");
        assert!(peak > 0.2, "{peak}");
        set(&mut y, 0x28, 0);
        run(&mut y);
        assert_eq!(run(&mut y).1, 0.0);
    }
}
