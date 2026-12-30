//! Son de la Game Boy. Adapté d'ares (`ares/gb/apu`), cadencé à 2 MHz.

use emu_core::persist;

#[derive(Default)]
struct Envelope {
    start: u8,
    up: bool,
    pace: u8,
    timer: u8,
    volume: u8,
}
persist!(Envelope { start, up, pace, timer, volume });

impl Envelope {
    fn dac(&self) -> bool {
        self.start != 0 || self.up
    }
    fn write(&mut self, v: u8) {
        (self.start, self.up, self.pace) = (v >> 4, v & 8 != 0, v & 7);
    }
    fn read(&self) -> u8 {
        self.start << 4 | (self.up as u8) << 3 | self.pace
    }
    fn trigger(&mut self) {
        self.timer = if self.pace == 0 { 8 } else { self.pace };
        self.volume = self.start;
    }
    fn clock(&mut self) {
        if self.pace == 0 {
            return;
        }
        self.timer = self.timer.wrapping_sub(1);
        if self.timer == 0 {
            self.timer = self.pace;
            if self.up && self.volume < 15 {
                self.volume += 1;
            } else if !self.up && self.volume > 0 {
                self.volume -= 1;
            }
        }
    }
}

/// Partie commune aux quatre voies : activation et compteur de durée.
#[derive(Default)]
struct Length {
    on: bool,
    counter: bool,
    left: u16,
}
persist!(Length { on, counter, left });

impl Length {
    fn clock(&mut self) {
        if self.counter && self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.on = false;
            }
        }
    }
    /// Écriture de NRx4. `odd` : la prochaine étape ne décompte pas les durées.
    fn control(&mut self, v: u8, odd: bool, max: u16, dac: bool) -> bool {
        let enable = v & 0x40 != 0;
        if odd && !self.counter && enable && self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.on = false;
            }
        }
        self.counter = enable;
        if v & 0x80 == 0 {
            return false;
        }
        self.on = dac;
        if self.left == 0 {
            self.left = max - (odd && enable) as u16;
        }
        true
    }
}

#[derive(Default)]
struct Square {
    len: Length,
    env: Envelope,
    duty: u8,
    freq: u16,
    period: u16,
    phase: u8,
    out: bool,
    sweep_reg: u8,
    sweep_timer: u8,
    sweep_on: bool,
    sweep_negated: bool,
    shadow: u16,
}
persist!(Square { len, env, duty, freq, period, phase, out, sweep_reg, sweep_timer, sweep_on, sweep_negated, shadow });

impl Square {
    /// Avance de `n` cycles et rend la somme des niveaux de chacun.
    fn run(&mut self, mut n: u16) -> u32 {
        let mut sum = 0;
        while self.period > 0 && n >= self.period {
            sum += self.sample() as u32 * (self.period - 1) as u32;
            n -= self.period;
            self.period = 2 * (2048 - self.freq);
            self.phase = (self.phase + 1) & 7;
            self.out = match self.duty {
                0 => self.phase == 6,
                1 => self.phase >= 6,
                2 => self.phase >= 4,
                _ => self.phase <= 5,
            };
            sum += self.sample() as u32;
        }
        self.period = self.period.saturating_sub(n);
        sum + self.sample() as u32 * n as u32
    }
    fn sample(&self) -> u8 {
        if self.len.on && self.out { self.env.volume } else { 0 }
    }
    fn sweep_pace(&self) -> u8 {
        self.sweep_reg >> 4 & 7
    }
    fn sweep(&mut self, update: bool) {
        self.sweep_negated = self.sweep_reg & 8 != 0;
        let delta = self.shadow >> (self.sweep_reg & 7);
        let f = if self.sweep_negated { self.shadow.wrapping_sub(delta) } else { self.shadow + delta };
        if f as i16 > 2047 {
            self.len.on = false;
        } else if update && self.sweep_reg & 7 != 0 {
            self.shadow = f & 2047;
            self.freq = f & 2047;
        }
    }
    fn clock_sweep(&mut self) {
        self.sweep_timer = self.sweep_timer.wrapping_sub(1);
        if self.sweep_timer == 0 {
            let pace = self.sweep_pace();
            self.sweep_timer = if pace == 0 { 8 } else { pace };
            if self.sweep_on && pace != 0 {
                self.sweep(true);
                self.sweep(false);
            }
        }
    }
    fn control(&mut self, v: u8, odd: bool, has_sweep: bool) {
        self.freq = self.freq & 0xFF | (v as u16 & 7) << 8;
        if !self.len.control(v, odd, 64, self.env.dac()) {
            return;
        }
        self.period = 2 * (2048 - self.freq);
        self.env.trigger();
        if has_sweep {
            self.shadow = self.freq;
            self.sweep_negated = false;
            let pace = self.sweep_pace();
            self.sweep_timer = if pace == 0 { 8 } else { pace };
            self.sweep_on = pace != 0 || self.sweep_reg & 7 != 0;
            if self.sweep_reg & 7 != 0 {
                self.sweep(false);
            }
        }
    }
}

#[derive(Default)]
struct Wave {
    len: Length,
    dac: bool,
    volume: u8,
    freq: u16,
    period: u16,
    ram: [u8; 16],
    pos: u8,
    sample: u8,
    /// La puce vient de lire un échantillon : seul moment où la Game Boy
    /// d'origine laisse le processeur accéder à cette mémoire.
    hold: u8,
}
persist!(Wave { len, dac, volume, freq, period, ram, pos, sample, hold });

impl Wave {
    fn run(&mut self, mut n: u16) -> u32 {
        let mut sum = 0;
        while self.period > 0 && n >= self.period {
            sum += self.out() as u32 * (self.period - 1) as u32;
            n -= self.period;
            self.period = 2048 - self.freq;
            self.pos = (self.pos + 1) & 31;
            self.sample = self.ram[self.pos as usize >> 1] >> (if self.pos & 1 != 0 { 0 } else { 4 }) & 15;
            self.hold = 1;
            sum += self.out() as u32;
        }
        self.period = self.period.saturating_sub(n);
        self.hold = self.hold.saturating_sub(n as u8);
        sum + self.out() as u32 * n as u32
    }
    fn out(&self) -> u8 {
        if self.len.on { self.sample >> [4, 0, 1, 2][self.volume as usize] } else { 0 }
    }
    fn control(&mut self, v: u8, odd: bool, cgb: bool) {
        self.freq = self.freq & 0xFF | (v as u16 & 7) << 8;
        // Relancer la voie pendant sa lecture abîme la mémoire sur Game Boy d'origine.
        if v & 0x80 != 0 && !cgb && self.len.on && self.period == 1 {
            let i = (self.pos as usize + 1 & 31) >> 1;
            if i < 4 {
                self.ram[0] = self.ram[i];
            } else {
                self.ram.copy_within(i & !3..(i & !3) + 4, 0);
            }
        }
        if self.len.control(v, odd, 256, self.dac) {
            self.period = 2048 - self.freq + 3;
            (self.pos, self.hold) = (0, 0);
        }
    }
    fn slot(&self, a: u8, cgb: bool) -> Option<usize> {
        if !self.len.on {
            Some(a as usize & 15)
        } else if cgb || self.hold > 0 {
            Some(self.pos as usize >> 1)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Noise {
    len: Length,
    env: Envelope,
    reg: u8,
    period: u32,
    lfsr: u16,
}
persist!(Noise { len, env, reg, period, lfsr });

impl Noise {
    fn full_period(&self) -> u32 {
        let d = self.reg as u32 & 7;
        (if d == 0 { 4 } else { d * 8 }) << (self.reg >> 4)
    }
    fn run(&mut self, mut n: u32) -> u32 {
        let mut sum = 0;
        while self.period > 0 && n >= self.period {
            sum += self.sample() as u32 * (self.period - 1);
            n -= self.period;
            self.period = self.full_period();
            if self.reg >> 4 < 14 {
                let bit = (self.lfsr ^ self.lfsr >> 1) & 1;
                self.lfsr >>= 1;
                self.lfsr = self.lfsr & !(1 << 14) | bit << 14;
                if self.reg & 8 != 0 {
                    self.lfsr = self.lfsr & !(1 << 6) | bit << 6;
                }
            }
            sum += self.sample() as u32;
        }
        self.period = self.period.saturating_sub(n);
        sum + self.sample() as u32 * n
    }
    fn sample(&self) -> u8 {
        if self.len.on && self.lfsr & 1 == 0 { self.env.volume } else { 0 }
    }
}

/// Un échantillon de sortie pour 16 cycles à 2 MHz.
pub const OUTPUT_RATE: f64 = 131_072.0;

#[derive(Default)]
pub struct Apu {
    on: bool,
    sq1: Square,
    sq2: Square,
    wave: Wave,
    noise: Noise,
    nr50: u8,
    nr51: u8,
    phase: u8,
    acc: [f32; 2],
    acc_n: u8,
    cap: [f32; 2],
    /// Cycles passés, pas encore calculés : rien ne les distingue tant que personne ne regarde.
    owed: u8,
    pub cgb: bool,
    /// Volume par voie, choisi par l'utilisateur.
    pub gains: [f32; 4],
    pub out: Vec<[f32; 2]>,
}
persist!(Apu { on, sq1, sq2, wave, noise, nr50, nr51, phase, acc, acc_n, cap });

impl Apu {
    pub fn new(cgb: bool) -> Self {
        Self { cgb, gains: [1.0; 4], ..Default::default() }
    }

    /// Un cycle à 2 MHz.
    pub fn run(&mut self) {
        self.owed += 1;
        if self.acc_n + self.owed == 16 {
            self.settle();
        }
    }

    /// Rattrape les cycles en attente. À faire avant toute lecture, écriture ou sauvegarde.
    pub fn settle(&mut self) {
        let n = std::mem::take(&mut self.owed);
        if n == 0 {
            return;
        }
        let s = [self.sq1.run(n as u16), self.sq2.run(n as u16), self.wave.run(n as u16), self.noise.run(n as u32)];
        if self.on {
            for (i, s) in s.iter().enumerate() {
                let s = *s as f32 * self.gains[i];
                if self.nr51 >> (4 + i) & 1 != 0 {
                    self.acc[0] += s * ((self.nr50 >> 4 & 7) + 1) as f32;
                }
                if self.nr51 >> i & 1 != 0 {
                    self.acc[1] += s * ((self.nr50 & 7) + 1) as f32;
                }
            }
        }
        self.acc_n += n;
        if self.acc_n == 16 {
            let mut o = [0.0; 2];
            for c in 0..2 {
                // 4 voies × 15 × volume 8 × 16 cycles, puis condensateur de sortie (~20 Hz).
                let x = self.acc[c] / (60.0 * 8.0 * 16.0);
                o[c] = x - self.cap[c];
                self.cap[c] += o[c] * 0.00096;
            }
            self.out.push(o);
            self.acc = [0.0; 2];
            self.acc_n = 0;
        }
    }

    /// Séquenceur à 512 Hz, piloté par le registre DIV.
    pub fn sequencer(&mut self) {
        if !self.on {
            return;
        }
        self.settle();
        if self.phase & 1 == 0 {
            self.sq1.len.clock();
            self.sq2.len.clock();
            self.wave.len.clock();
            self.noise.len.clock();
        }
        if self.phase & 3 == 2 {
            self.sq1.clock_sweep();
        }
        if self.phase == 7 {
            for (on, env) in [
                (self.sq1.len.on, &mut self.sq1.env),
                (self.sq2.len.on, &mut self.sq2.env),
                (self.noise.len.on, &mut self.noise.env),
            ] {
                if on {
                    env.clock();
                }
            }
        }
        self.phase = (self.phase + 1) & 7;
    }

    pub fn read(&mut self, a: u8) -> u8 {
        self.settle();
        let len = |l: &Length| 0xBF | (l.counter as u8) << 6;
        match a {
            0x10 => 0x80 | self.sq1.sweep_reg,
            0x11 => self.sq1.duty << 6 | 0x3F,
            0x12 => self.sq1.env.read(),
            0x14 => len(&self.sq1.len),
            0x16 => self.sq2.duty << 6 | 0x3F,
            0x17 => self.sq2.env.read(),
            0x19 => len(&self.sq2.len),
            0x1A => (self.wave.dac as u8) << 7 | 0x7F,
            0x1C => self.wave.volume << 5 | 0x9F,
            0x1E => len(&self.wave.len),
            0x21 => self.noise.env.read(),
            0x22 => self.noise.reg,
            0x23 => len(&self.noise.len),
            0x24 => self.nr50,
            0x25 => self.nr51,
            0x26 => {
                0x70 | (self.on as u8) << 7
                    | (self.noise.len.on as u8) << 3
                    | (self.wave.len.on as u8) << 2
                    | (self.sq2.len.on as u8) << 1
                    | self.sq1.len.on as u8
            }
            0x30..=0x3F => self.wave.slot(a, self.cgb).map_or(0xFF, |i| self.wave.ram[i]),
            0x76 if self.cgb => self.sq1.sample() | self.sq2.sample() << 4,
            0x77 if self.cgb => self.wave.out() | self.noise.sample() << 4,
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, a: u8, mut v: u8) {
        self.settle();
        if let 0x30..=0x3F = a {
            if let Some(i) = self.wave.slot(a, self.cgb) {
                self.wave.ram[i] = v;
            }
            return;
        }
        if !self.on && a != 0x26 {
            // Éteinte, seule la Game Boy d'origine accepte encore les durées.
            if self.cgb || !matches!(a, 0x11 | 0x16 | 0x1B | 0x20) {
                return;
            }
            if a != 0x1B {
                v &= 0x3F;
            }
        }
        let odd = self.phase & 1 != 0;
        match a {
            0x10 => {
                self.sq1.sweep_reg = v & 0x7F;
                if self.sq1.sweep_on && self.sq1.sweep_negated && v & 8 == 0 {
                    self.sq1.len.on = false;
                }
            }
            0x11 => (self.sq1.duty, self.sq1.len.left) = (v >> 6, 64 - (v as u16 & 63)),
            0x12 => {
                self.sq1.env.write(v);
                self.sq1.len.on &= self.sq1.env.dac();
            }
            0x13 => self.sq1.freq = self.sq1.freq & 0x700 | v as u16,
            0x14 => self.sq1.control(v, odd, true),
            0x16 => (self.sq2.duty, self.sq2.len.left) = (v >> 6, 64 - (v as u16 & 63)),
            0x17 => {
                self.sq2.env.write(v);
                self.sq2.len.on &= self.sq2.env.dac();
            }
            0x18 => self.sq2.freq = self.sq2.freq & 0x700 | v as u16,
            0x19 => self.sq2.control(v, odd, false),
            0x1A => {
                self.wave.dac = v & 0x80 != 0;
                self.wave.len.on &= self.wave.dac;
            }
            0x1B => self.wave.len.left = 256 - v as u16,
            0x1C => self.wave.volume = v >> 5 & 3,
            0x1D => self.wave.freq = self.wave.freq & 0x700 | v as u16,
            0x1E => self.wave.control(v, odd, self.cgb),
            0x20 => self.noise.len.left = 64 - (v as u16 & 63),
            0x21 => {
                self.noise.env.write(v);
                self.noise.len.on &= self.noise.env.dac();
            }
            0x22 => {
                self.noise.reg = v;
                self.noise.period = self.noise.full_period();
            }
            0x23 => {
                let dac = self.noise.env.dac();
                if self.noise.len.control(v, odd, 64, dac) {
                    self.noise.lfsr = 0x7FFF;
                    self.noise.period = self.noise.full_period();
                    self.noise.env.trigger();
                }
            }
            0x24 => self.nr50 = v,
            0x25 => self.nr51 = v,
            0x26 => {
                let on = v & 0x80 != 0;
                if self.on && !on {
                    let keep = |l: &Length| Length { left: if self.cgb { 0 } else { l.left }, ..Default::default() };
                    let (l1, l2, lw, ln) = (keep(&self.sq1.len), keep(&self.sq2.len), keep(&self.wave.len), keep(&self.noise.len));
                    self.sq1 = Square { len: l1, ..Default::default() };
                    self.sq2 = Square { len: l2, ..Default::default() };
                    self.wave = Wave { len: lw, ram: self.wave.ram, ..Default::default() };
                    self.noise = Noise { len: ln, ..Default::default() };
                    (self.nr50, self.nr51) = (0, 0);
                } else if !self.on && on {
                    self.phase = 0;
                }
                self.on = on;
            }
            _ => {}
        }
    }
}
