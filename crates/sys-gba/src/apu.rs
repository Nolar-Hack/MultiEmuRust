//! Son : les quatre voix de la Game Boy et deux canaux de son numérique.

use emu_core::persist;

/// Un échantillon sort tous les 256 cycles.
pub const SAMPLE: u32 = 256;

#[derive(Default, Clone, Copy)]
struct Voice {
    on: bool,
    /// Enveloppe : période, sens, départ, attente, volume.
    env: [u8; 4],
    level: u8,
    length: u16,
    timed: bool,
    freq: u32,
    period: u32,
    duty: u8,
    phase: u8,
    signal: bool,
    out: u8,
    /// Balayage : décalage, sens, période, attente, actif, a descendu, fréquence.
    sweep: [u8; 3],
    sweep_wait: u8,
    sweep_on: bool,
    sweep_down: bool,
    shadow: u32,
    lfsr: u16,
    noise: u8,
}
persist!(Voice { on, env, level, length, timed, freq, period, duty, phase, signal, out, sweep, sweep_wait, sweep_on, sweep_down, shadow, lfsr, noise });

impl Voice {
    fn dac(&self) -> bool {
        self.env[2] != 0 || self.env[1] != 0
    }
    fn write_env(&mut self, v: u8) {
        self.env = [v & 7, v >> 3 & 1, v >> 4, self.env[3]];
        self.on &= self.dac();
    }
    fn read_env(&self) -> u8 {
        self.env[0] | self.env[1] << 3 | self.env[2] << 4
    }
    fn start(&mut self) {
        self.on = self.dac();
        (self.env[3], self.level) = (self.env[0], self.env[2]);
    }
    fn clock_length(&mut self, limit: u16) {
        if self.on && self.timed {
            self.length = (self.length + 1) % limit;
            self.on = self.length != 0;
        }
    }
    fn clock_env(&mut self) {
        if self.on && self.env[0] != 0 {
            self.env[3] = self.env[3].wrapping_sub(1) & 7;
            if self.env[3] == 0 {
                self.env[3] = self.env[0];
                if self.env[1] == 0 { self.level = self.level.saturating_sub(1) } else { self.level = (self.level + 1).min(15) }
            }
        }
    }
    /// Avance de `n` pas d'un coup : rien n'écoute la voie entre deux échantillons.
    fn square(&mut self, mut n: u32) {
        while self.period > 0 && n >= self.period {
            n -= self.period;
            self.period = 2 * (2048 - self.freq);
            self.phase = self.phase + 1 & 7;
            self.signal = match self.duty { 0 => self.phase == 6, 1 => self.phase >= 6, 2 => self.phase >= 4, _ => self.phase <= 5 };
        }
        self.period = self.period.saturating_sub(n);
        self.out = if self.on && self.signal { self.level } else { 0 };
    }
    fn run_sweep(&mut self, update: bool) {
        if !self.sweep_on {
            return;
        }
        self.sweep_down = self.sweep[1] != 0;
        let delta = (self.shadow >> self.sweep[0]) as i32;
        let f = self.shadow as i32 + if self.sweep_down { -delta } else { delta };
        if f > 2047 {
            self.on = false;
        } else if self.sweep[0] != 0 && update {
            self.shadow = f as u32 & 2047;
            self.freq = self.shadow;
            self.period = 2 * (2048 - self.freq);
        }
    }
    fn clock_sweep(&mut self) {
        if self.on && self.sweep[2] != 0 {
            self.sweep_wait = self.sweep_wait.wrapping_sub(1) & 7;
            if self.sweep_wait == 0 {
                self.sweep_wait = self.sweep[2];
                self.run_sweep(true);
                self.run_sweep(false);
            }
        }
    }
    fn noise_period(&self) -> u32 {
        let d = (self.noise & 7) as u32;
        (if d == 0 { 4 } else { d * 8 }) << (self.noise >> 4)
    }
    fn run_noise(&mut self, mut n: u32) {
        while self.period > 0 && n >= self.period {
            n -= self.period;
            self.period = self.noise_period();
            if self.noise >> 4 < 14 {
                let bit = (self.lfsr ^ self.lfsr >> 1) & 1;
                self.lfsr = self.lfsr >> 1 ^ bit << if self.noise & 8 != 0 { 6 } else { 14 };
            }
        }
        self.period = self.period.saturating_sub(n);
        self.out = if self.on && self.lfsr & 1 == 0 { self.level } else { 0 };
    }
}

#[derive(Default)]
struct Wave {
    double: bool,
    bank: usize,
    dac: bool,
    volume: u8,
    ram: Vec<u8>,
    at: usize,
    playing: usize,
    sample: u8,
}
persist!(Wave { double, bank, dac, volume, ram, at, playing, sample });

#[derive(Default)]
struct Fifo {
    words: [u32; 8],
    read: u8,
    write: u8,
    buffer: u32,
    used: u8,
    now: i8,
    held: i8,
    /// Échantillon précédent et moment du dernier : pour adoucir.
    before: i8,
    since: u64,
    span: u32,
}
persist!(Fifo { words, read, write, buffer, used, now, held, before, since, span });
impl Fifo {
    fn size(&self) -> u8 {
        self.write.wrapping_sub(self.read) & 7
    }
}

pub struct Apu {
    time: u64,
    clock: u32,
    base: u32,
    step: u8,
    voices: [Voice; 4],
    wave: Wave,
    fifo: [Fifo; 2],
    master: bool,
    /// NR50, NR51, SOUNDCNT_H, SOUNDBIAS.
    mix: [u8; 2],
    control: u16,
    bias: u16,
    psg: [f32; 2],

    /// Carrés, onde, bruit, numérique A et B.
    pub volumes: [f32; 6],
    pub smooth: bool,
    sum: [f32; 2],
    slow: [f32; 2],
    pub out: Vec<[f32; 2]>,
}
persist!(Apu { time, clock, base, step, voices, wave, fifo, master, mix, control, bias, psg, sum, slow });

impl Apu {
    pub fn new() -> Self {
        Self {
            time: 0, clock: 0, base: 0, step: 0, voices: [Voice::default(); 4], wave: Wave { ram: vec![0; 64], ..Wave::default() }, fifo: Default::default(),
            master: false, mix: [0; 2], control: 0, bias: 0, psg: [0.0; 2], volumes: [1.0; 6], smooth: false, sum: [0.0; 2], slow: [0.0; 2], out: vec![],
        }
    }
    pub fn set_bias(&mut self, v: u16) {
        self.bias = v;
    }

    pub fn run(&mut self, now: u64) {
        while self.time + 8 <= now {
            // D'un trait jusqu'au prochain échantillon, ou au prochain battement des durées.
            let left = ((now - self.time) >> 3).min(8 - (self.clock & 7) as u64) as u32;
            let n = left.min(4096 - self.base);
            self.voices(n);
            self.time += n as u64 * 8;
            self.clock = self.clock.wrapping_add(n);
            if self.clock & 7 == 0 {
                self.sample();
            }
        }
    }

    #[inline]
    fn voices(&mut self, n: u32) {
        if self.base == 0 {
            if self.step & 1 == 0 {
                for (i, v) in self.voices.iter_mut().enumerate() {
                    v.clock_length(if i == 2 { 256 } else { 64 });
                }
            }
            if self.step & 3 == 2 {
                self.voices[0].clock_sweep();
            }
            if self.step == 7 {
                for i in [0, 1, 3] {
                    self.voices[i].clock_env();
                }
            }
            self.step = self.step + 1 & 7;
        }
        self.base = self.base + n & 4095;
        let [a, b, w, noise] = &mut self.voices;
        if a.on {
            a.square(n);
        }
        if b.on {
            b.square(n);
        }
        if w.on {
            let mut n = n;
            while w.period > 0 && n >= w.period {
                n -= w.period;
                w.period = 2048 - w.freq;
                let r = &mut self.wave;
                r.sample = r.ram[r.playing << 5 | r.at];
                r.at = r.at + 1 & 31;
                if r.at == 0 {
                    r.playing ^= r.double as usize;
                }
            }
            w.period = w.period.wrapping_sub(n);
            w.out = (self.wave.sample as u32 * [0, 4, 2, 1, 3, 3, 3, 3][self.wave.volume as usize] / 4) as u8;
        }
        if noise.on {
            noise.run_noise(n);
        }
    }

    fn sample(&mut self) {
        let quality = self.bias >> 14;
        if self.clock & (63 >> (3 - quality)) == 0 {
            let v: [f32; 4] = std::array::from_fn(|i| if self.voices[i].on { self.voices[i].out as f32 * self.volumes[i] } else { 0.0 });
            let scale = 2.0 / (8 >> (self.control & 3)) as f32;
            for side in 0..2 {
                // Bits de poids faible : droite.
                let shift = if side == 0 { 4 } else { 0 };
                let gain = ((self.mix[0] >> shift & 7) + 1) as f32 * scale;
                self.psg[side] = if self.master { (0..4).filter(|i| self.mix[1] >> (shift + i) & 1 != 0).map(|i| v[i]).sum::<f32>() * gain } else { 0.0 };
            }
            for f in &mut self.fifo {
                f.held = f.now;
            }
        }
        for side in 0..2 {
            let mut s = (self.bias & 0x3FF) as f32 - 512.0 + self.psg[side];
            for (i, f) in self.fifo.iter().enumerate() {
                if self.control >> (9 - side + i * 4) & 1 != 0 {
                    let v = if self.smooth && f.span > 0 {
                        let t = (self.time.saturating_sub(f.since) as f32 / f.span as f32).min(1.0);
                        f.before as f32 + (f.now as f32 - f.before as f32) * t
                    } else {
                        f.held as f32
                    };
                    s += v * (1 << (self.control >> (2 + i) & 1)) as f32 * self.volumes[4 + i];
                }
            }
            self.sum[side] += s.clamp(-1024.0, 1023.0);
        }
        if self.clock & 31 == 0 {
            let s = std::mem::take(&mut self.sum).map(|v| v / 4096.0);
            // Le condensateur de sortie retire la composante continue.
            for side in 0..2 {
                self.slow[side] += (s[side] - self.slow[side]) * 0.0019;
            }
            self.out.push([s[0] - self.slow[0], s[1] - self.slow[1]]);
        }
    }

    pub fn fifo_timer(&self, n: usize) -> usize {
        (self.control >> (10 + n * 4) & 1) as usize
    }
    /// Passe au son suivant ; donne le nombre de mots encore en attente.
    pub fn fifo_next(&mut self, n: usize, now: u64) -> u8 {
        let f = &mut self.fifo[n];
        if f.used < 4 {
            f.before = f.now;
            f.now = (f.buffer >> (f.used * 8)) as i8;
            f.used += 1;
            f.span = (now - f.since).min(4096) as u32;
            f.since = now;
        }
        if f.size() > 0 && f.used >= 4 {
            f.used = 0;
            f.buffer = f.words[f.read as usize];
            f.read = f.read + 1 & 7;
        }
        f.size()
    }

    pub fn read(&self, a: u32) -> Option<u8> {
        let v = &self.voices;
        Some(match a {
            0x60 => v[0].sweep[0] | v[0].sweep[1] << 3 | v[0].sweep[2] << 4,
            0x62 => v[0].duty << 6,
            0x63 => v[0].read_env(),
            0x65 => (v[0].timed as u8) << 6,
            0x68 => v[1].duty << 6,
            0x69 => v[1].read_env(),
            0x6D => (v[1].timed as u8) << 6,
            0x70 => (self.wave.double as u8) << 5 | (self.wave.bank as u8) << 6 | (self.wave.dac as u8) << 7,
            0x73 => self.wave.volume << 5,
            0x75 => (v[2].timed as u8) << 6,
            0x79 => v[3].read_env(),
            0x7C => v[3].noise,
            0x7D => (v[3].timed as u8) << 6,
            0x80 | 0x81 => self.mix[a as usize & 1],
            0x82 => self.control as u8 & 15,
            0x83 => (self.control >> 8) as u8 & 0x77,
            0x84 => v.iter().enumerate().fold((self.master as u8) << 7, |r, (i, v)| r | (v.on as u8) << i),
            0x88 => self.bias as u8,
            0x89 => (self.bias >> 8) as u8 & 0xC3,
            0x60..=0x8B => 0,
            0x90..=0x9F => {
                let at = self.free_bank() << 5 | (a as usize & 15) << 1;
                self.wave.ram[at] << 4 | self.wave.ram[at + 1]
            }
            _ => return None,
        })
    }
    fn free_bank(&self) -> usize {
        !(self.wave.bank != 0 && self.master) as usize
    }

    pub fn write(&mut self, a: u32, d: u8) {
        if !self.master && a < 0x80 {
            return;
        }
        let low = |f: u32| f & 0x700 | d as u32;
        let high = |f: u32| f & 0xFF | (d as u32 & 7) << 8;
        let (timed, start) = (d & 0x40 != 0, d & 0x80 != 0);
        match a {
            0x60 => {
                let v = &mut self.voices[0];
                if v.sweep_down && v.sweep[1] != 0 && d & 8 == 0 {
                    v.on = false;
                }
                v.sweep = [d & 7, d >> 3 & 1, d >> 4 & 7];
            }
            0x62 | 0x68 => {
                let v = &mut self.voices[(a == 0x68) as usize];
                (v.length, v.duty) = (d as u16 & 63, d >> 6);
            }
            0x63 | 0x69 => self.voices[(a == 0x69) as usize].write_env(d),
            0x64 | 0x6C => {
                let v = &mut self.voices[(a == 0x6C) as usize];
                v.freq = low(v.freq);
            }
            0x65 | 0x6D => {
                let i = (a == 0x6D) as usize;
                let v = &mut self.voices[i];
                (v.freq, v.timed) = (high(v.freq), timed);
                if start {
                    v.start();
                    v.period = 2 * (2048 - v.freq);
                    if i == 0 {
                        (v.shadow, v.sweep_wait, v.sweep_down) = (v.freq, v.sweep[2], false);
                        v.sweep_on = v.sweep[2] != 0 || v.sweep[0] != 0;
                        if v.sweep[0] != 0 {
                            v.run_sweep(false);
                        }
                    }
                }
            }
            0x70 => {
                (self.wave.double, self.wave.bank, self.wave.dac) = (d & 0x20 != 0, (d >> 6 & 1) as usize, d & 0x80 != 0);
                self.voices[2].on &= self.wave.dac;
            }
            0x72 => self.voices[2].length = d as u16,
            0x73 => self.wave.volume = d >> 5,
            0x74 => self.voices[2].freq = low(self.voices[2].freq),
            0x75 => {
                let v = &mut self.voices[2];
                (v.freq, v.timed) = (high(v.freq), timed);
                if start {
                    v.on = self.wave.dac;
                    v.period = 2048 - v.freq;
                    (self.wave.at, self.wave.playing) = (0, if self.wave.double { 0 } else { self.wave.bank });
                }
            }
            0x78 => self.voices[3].length = d as u16 & 63,
            0x79 => self.voices[3].write_env(d),
            0x7C => {
                let v = &mut self.voices[3];
                v.noise = d;
                v.period = v.noise_period();
            }
            0x7D => {
                let v = &mut self.voices[3];
                v.timed = timed;
                if start {
                    v.start();
                    v.lfsr = 0x7FFF;
                }
            }
            0x80 | 0x81 => {
                if self.master {
                    self.mix[a as usize & 1] = d;
                }
            }
            0x82 => self.control = self.control & 0xFF00 | d as u16 & 15,
            0x83 => {
                self.control = self.control & 0xFF | (d as u16 & 0x77) << 8;
                for i in 0..2 {
                    if d >> (3 + i * 4) & 1 != 0 {
                        self.fifo[i] = Fifo::default();
                    }
                }
            }
            0x84 => {
                self.master = start;
                if !start {
                    // Éteindre la puce efface ses réglages.
                    let lengths = self.voices.map(|v| v.length);
                    self.voices = std::array::from_fn(|i| Voice { length: lengths[i], ..Voice::default() });
                    self.mix = [0; 2];
                    (self.wave.double, self.wave.bank, self.wave.dac, self.wave.volume) = (false, 0, false, 0);
                }
            }
            0x88 => self.bias = self.bias & 0xFF00 | d as u16 & 0xFE,
            0x89 => self.bias = self.bias & 0xFF | (d as u16 & 0xC3) << 8,
            0x90..=0x9F => {
                let at = self.free_bank() << 5 | (a as usize & 15) << 1;
                (self.wave.ram[at], self.wave.ram[at + 1]) = (d >> 4, d & 15);
            }
            0xA0..=0xA7 => {
                let f = &mut self.fifo[(a >> 2 & 1) as usize];
                let shift = (a & 3) * 8;
                let w = &mut f.words[f.write as usize];
                *w = *w & !(0xFF << shift) | (d as u32) << shift;
                if a & 3 == 3 {
                    f.write = f.write + 1 & 7;
                }
            }
            _ => {}
        }
    }
}
