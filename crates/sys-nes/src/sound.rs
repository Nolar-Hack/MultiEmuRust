//! Puces de son ajoutées par les cartouches Famicom et par le lecteur de disquettes.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;
use snd_ym2413::Ym2413;

#[derive(Default, Clone, Copy)]
struct Square {
    always: bool,
    duty: u8,
    volume: u8,
    enable: bool,
    period: u16,
    counter: u16,
    step: u8,
    out: u8,
}
persist!(Square { always, duty, volume, enable, period, counter, step, out });

/// Deux carrés et une dent de scie, par Konami.
#[derive(Default)]
pub struct Vrc6 {
    squares: [Square; 2],
    rate: u8,
    enable: bool,
    period: u16,
    counter: u16,
    phase: bool,
    stage: u8,
    sum: u8,
}
persist!(Vrc6 { squares, rate, enable, period, counter, phase, stage, sum });

impl Vrc6 {
    pub fn write(&mut self, channel: usize, r: u16, v: u8) {
        let set = |p: &mut u16| *p = if r == 1 { *p & 0xF00 | v as u16 } else { *p & 0xFF | (v as u16 & 15) << 8 };
        if channel == 2 {
            match r {
                0 => self.rate = v & 63,
                _ => {
                    set(&mut self.period);
                    if r == 2 {
                        self.enable = v & 0x80 != 0;
                    }
                }
            }
            return;
        }
        let s = &mut self.squares[channel];
        match r {
            0 => (s.volume, s.duty, s.always) = (v & 15, v >> 4 & 7, v & 0x80 != 0),
            1 | 2 => {
                set(&mut s.period);
                if r == 2 {
                    s.enable = v & 0x80 != 0;
                }
            }
            _ => {}
        }
    }
    fn clock(&mut self) -> f32 {
        let mut out = 0;
        for s in &mut self.squares {
            if s.counter == 0 {
                s.counter = s.period + 1;
                s.step = s.step + 1 & 15;
                s.out = if s.always || s.step > s.duty { s.volume } else { 0 };
            }
            s.counter -= 1;
            if s.enable {
                out += s.out;
            }
        }
        if self.counter == 0 {
            self.counter = self.period + 1;
            self.phase = !self.phase;
            if !self.phase {
                self.sum = self.sum.wrapping_add(self.rate);
                self.stage += 1;
                if self.stage == 7 {
                    (self.stage, self.sum) = (0, 0);
                }
            }
        }
        self.counter -= 1;
        if self.enable {
            out += self.sum >> 3;
        }
        out as f32 * (-0.5 / 61.0)
    }
}

/// Jusqu'à huit ondes dessinées, par Namco.
pub struct N163 {
    ram: Vec<u8>,
    address: u8,
    step: bool,
    divider: u8,
    channel: u8,
    out: [i16; 8],
    level: f32,
}
persist!(N163 { ram, address, step, divider, channel, out, level });

impl N163 {
    pub fn select(&mut self, v: u8) {
        (self.address, self.step) = (v & 0x7F, v & 0x80 != 0);
    }
    fn next(&mut self) -> usize {
        let a = self.address;
        self.address = a + self.step as u8 & 0x7F;
        a as usize
    }
    pub fn read(&mut self) -> u8 {
        let a = self.next();
        self.ram[a]
    }
    pub fn write(&mut self, v: u8) {
        let a = self.next();
        self.ram[a] = v;
    }
    fn clock(&mut self) -> f32 {
        self.divider += 1;
        if self.divider < 15 {
            return self.level;
        }
        self.divider = 0;
        let r = &mut self.ram;
        let a = 0x40 | (7 - self.channel as usize) << 3;
        let wide = |i: usize| (r[a + i + 4] as u32) << 16 | (r[a + i + 2] as u32) << 8 | r[a + i] as u32;
        let (freq, length) = (wide(0) & 0x3_FFFF, 256 - (r[a + 4] as u32 & 0xFC));
        let phase = (wide(1) + freq) % (length << 16);
        let at = (phase >> 16) as u8;
        let at = at.wrapping_add(r[a + 6]);
        let sample = r[at as usize >> 1] >> ((at & 1) * 4) & 15;
        self.out[self.channel as usize] = (sample as i16 - 8) * (r[a + 7] & 15) as i16;
        (r[a + 1], r[a + 3], r[a + 5]) = (phase as u8, (phase >> 8) as u8, (phase >> 16) as u8);
        let count = (r[0x7F] >> 4 & 7) + 1;
        self.channel = if self.channel + 1 >= count { 0 } else { self.channel + 1 };
        self.level = self.out[..count as usize].iter().sum::<i16>() as f32 / count as f32 / 510.0;
        self.level
    }
}

/// Puce à trois voix des micro-ordinateurs, dans la Sunsoft 5B.
#[derive(Default)]
pub struct Ay {
    register: u8,
    r: [u8; 16],
    divider: u8,
    tone: [(u16, bool); 3],
    noise: u8,
    flip: bool,
    lfsr: u32,
    noise_out: bool,
    counter: u32,
    envelope: u8,
    attack: bool,
    holding: bool,
    level: f32,
}
impl emu_core::Persist for Ay {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        self.register.persist(s);
        self.r.persist(s);
        self.divider.persist(s);
        for t in &mut self.tone {
            t.0.persist(s);
            t.1.persist(s);
        }
        self.noise.persist(s);
        self.flip.persist(s);
        self.lfsr.persist(s);
        self.noise_out.persist(s);
        self.counter.persist(s);
        self.envelope.persist(s);
        self.attack.persist(s);
        self.holding.persist(s);
        self.level.persist(s);
    }
}
impl Ay {
    pub fn select(&mut self, v: u8) {
        self.register = v & 15;
    }
    pub fn write(&mut self, v: u8) {
        self.r[self.register as usize] = v;
        if self.register == 13 {
            (self.counter, self.holding, self.attack) = (0, false, v & 4 != 0);
            self.envelope = if self.attack { 0 } else { 31 };
        }
    }
    fn envelope(&mut self) {
        if self.holding {
            return;
        }
        self.counter += 2;
        if self.counter < u16::from_le_bytes([self.r[11], self.r[12]]) as u32 {
            return;
        }
        self.counter = 0;
        let end = if self.attack { 31 } else { 0 };
        if self.envelope != end {
            self.envelope = if self.attack { self.envelope + 1 } else { self.envelope - 1 };
            return;
        }
        let shape = self.r[13];
        let (repeat, alternate, hold) = (shape & 8 != 0, shape & 2 != 0, shape & 1 != 0);
        if !repeat {
            (self.envelope, self.holding) = (0, true);
        } else if hold {
            self.envelope ^= if alternate { 31 } else { 0 };
            self.holding = true;
        } else if alternate {
            self.attack = !self.attack;
        } else {
            self.envelope = 31 - end;
        }
    }
    fn clock(&mut self) -> f32 {
        self.divider += 1;
        if self.divider < 16 {
            return self.level;
        }
        self.divider = 0;
        for i in 0..3 {
            let period = u16::from_le_bytes([self.r[i * 2], self.r[i * 2 + 1] & 15]);
            let t = &mut self.tone[i];
            t.0 += 1;
            if t.0 >= period {
                *t = (0, !t.1);
            }
        }
        self.noise += 1;
        if self.noise >= self.r[6] & 31 {
            self.noise = 0;
            self.flip = !self.flip;
            if self.flip {
                if self.lfsr == 0 {
                    self.lfsr = 1;
                }
                self.noise_out = self.lfsr & 1 == 0;
                self.lfsr = ((self.lfsr ^ self.lfsr >> 3) & 1) << 16 | self.lfsr >> 1;
            }
        }
        self.envelope();
        let mix = self.r[7];
        self.level = (0..3).filter(|i| (self.tone[*i].1 || mix >> i & 1 != 0) && (self.noise_out || mix >> (i + 3) & 1 != 0)).map(|i| {
            let v = self.r[8 + i];
            let level = if v & 0x10 != 0 { self.envelope } else { (v & 15) << 1 | 1 };
            2f32.powf((level as f32 - 31.0) / 2.0) * 0.75
        }).sum::<f32>().min(1.0);
        self.level
    }
}

#[derive(Default, Clone, Copy)]
struct Operator {
    master: u8,
    speed: u8,
    gain: u8,
    up: bool,
    enable: bool,
    frequency: u16,
    period: u32,
}
persist!(Operator { master, speed, gain, up, enable, frequency, period });
impl Operator {
    fn reload(&mut self) {
        self.period = 8 * (1 + self.speed as u32) * self.master as u32;
    }
    fn set(&mut self, v: u8) {
        (self.speed, self.up, self.enable) = (v & 63, v & 0x40 != 0, v & 0x80 == 0);
        if !self.enable {
            self.gain = self.speed;
        }
        self.reload();
    }
    fn envelope(&mut self) -> bool {
        if !self.enable || self.master == 0 {
            return false;
        }
        self.period = self.period.saturating_sub(1);
        if self.period > 0 {
            return false;
        }
        self.reload();
        if self.up && self.gain < 32 {
            self.gain += 1;
        } else if !self.up && self.gain > 0 {
            self.gain -= 1;
        }
        true
    }
}

/// Onde dessinée et modulée du lecteur de disquettes.
pub struct FdsAudio {
    enable: bool,
    envelopes: bool,
    volume: u8,
    carrier: Operator,
    modulator: Operator,
    disabled: bool,
    counter: i8,
    mod_phase: u16,
    pitch: i32,
    table: [u8; 64],
    table_at: u8,
    halt: bool,
    writable: bool,
    phase: u16,
    wave: [u8; 64],
    wave_at: u8,
}
persist!(FdsAudio {
    enable, envelopes, volume, carrier, modulator, disabled, counter, mod_phase, pitch, table, table_at, halt, writable,
    phase, wave, wave_at,
});
impl FdsAudio {
    pub fn read(&mut self, a: u16, open: u8) -> u8 {
        if !self.enable {
            return open;
        }
        match a {
            0x4040..=0x407F => open & 0xC0 | self.wave[a as usize & 63],
            0x4090 => open & 0xC0 | self.carrier.gain,
            0x4092 => open & 0xC0 | self.modulator.gain,
            _ => open,
        }
    }
    fn set_counter(&mut self, v: i32) {
        self.counter = ((v + 64).rem_euclid(128) - 64) as i8;
    }
    fn bend(&mut self) {
        let raw = self.counter as i32 * self.modulator.gain as i32;
        let mut v = raw >> 4;
        if raw & 15 != 0 && v & 0x80 == 0 {
            v += if self.counter < 0 { -1 } else { 2 };
        }
        if v >= 192 {
            v -= 256;
        } else if v < -64 {
            v += 256;
        }
        v *= self.carrier.frequency as i32;
        self.pitch = (v >> 6) + (v & 63 >= 32) as i32;
    }
    pub fn write(&mut self, a: u16, v: u8) {
        if a == 0x4023 {
            self.enable = v & 2 != 0;
        }
        if !self.enable {
            return;
        }
        let low = |f: u16| f & 0xF00 | v as u16;
        let high = |f: u16| f & 0xFF | (v as u16 & 15) << 8;
        match a {
            0x4040..=0x407F if self.writable => self.wave[a as usize & 63] = v & 63,
            0x4080 => self.carrier.set(v),
            0x4082 => self.carrier.frequency = low(self.carrier.frequency),
            0x4083 => {
                self.carrier.frequency = high(self.carrier.frequency);
                (self.envelopes, self.halt) = (v & 0x40 == 0, v & 0x80 != 0);
                if !self.envelopes {
                    self.carrier.reload();
                    self.modulator.reload();
                }
            }
            0x4084 => {
                self.modulator.set(v);
                self.bend();
            }
            0x4085 => {
                self.set_counter(v as i32 & 0x7F);
                self.bend();
            }
            0x4086 => self.modulator.frequency = low(self.modulator.frequency),
            0x4087 => {
                self.modulator.frequency = high(self.modulator.frequency);
                self.disabled = v & 0x80 != 0;
                if self.disabled {
                    self.mod_phase = 0;
                }
                self.modulator.reload();
            }
            0x4088 if self.disabled => for _ in 0..2 {
                self.table[self.table_at as usize] = v & 7;
                self.table_at = self.table_at + 1 & 63;
            },
            0x4089 => (self.volume, self.writable) = (v & 3, v & 0x80 != 0),
            0x408A => (self.carrier.master, self.modulator.master) = (v, v),
            _ => {}
        }
    }
    fn clock(&mut self) -> f32 {
        if !self.enable {
            return 0.0;
        }
        if self.envelopes && !self.halt {
            self.carrier.envelope();
            if self.modulator.envelope() {
                self.bend();
            }
        }
        if !self.disabled && self.modulator.frequency > 0 {
            let (phase, over) = self.mod_phase.overflowing_add(self.modulator.frequency);
            self.mod_phase = phase;
            if over {
                let step = [0, 1, 2, 4, -8, -4, -2, -1][self.table[self.table_at as usize] as usize];
                self.table_at = self.table_at + 1 & 63;
                self.set_counter(if step == -8 { 0 } else { self.counter as i32 + step });
                self.bend();
            }
        }
        let level = self.carrier.gain.min(32) as u32 * [36, 24, 17, 14][self.volume as usize];
        let out = self.wave[self.wave_at as usize] as u32 * level / 1152;
        if self.halt {
            self.wave_at = 0;
        } else {
            let speed = self.carrier.frequency as i32 + self.pitch;
            if speed > 0 && !self.writable {
                let (phase, over) = self.phase.overflowing_add(speed as u16);
                self.phase = phase;
                self.wave_at = self.wave_at + over as u8 & 63;
            }
        }
        out as f32 / 510.0
    }
}

pub struct Expansion {
    kind: u16,
    pub muted: bool,
    pub vrc6: Vrc6,
    pub vrc7: Ym2413,
    divider: u8,
    level: f32,
    pub n163: N163,
    pub ay: Ay,
    pub fds: FdsAudio,
}
impl emu_core::Persist for Expansion {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        self.muted.persist(s);
        match self.kind {
            24 | 26 => self.vrc6.persist(s),
            85 => {
                self.vrc7.persist(s);
                self.divider.persist(s);
                self.level.persist(s);
            }
            19 => self.n163.persist(s),
            69 => self.ay.persist(s),
            20 => self.fds.persist(s),
            _ => {}
        }
    }
}
impl Expansion {
    pub fn new(mapper: u16) -> Self {
        let slow = Operator { master: 0xFF, ..Operator::default() };
        Self {
            kind: mapper, muted: mapper == 85, vrc6: Vrc6::default(), vrc7: Ym2413::vrc7(), divider: 0, level: 0.0,
            n163: N163 { ram: vec![0; 128], address: 0, step: false, divider: 0, channel: 0, out: [0; 8], level: 0.0 },
            ay: Ay::default(),
            fds: FdsAudio {
                enable: false, envelopes: false, volume: 0, carrier: slow, modulator: slow, disabled: false, counter: 0,
                mod_phase: 0, pitch: 0, table: [0; 64], table_at: 0, halt: false, writable: false, phase: 0, wave: [0; 64],
                wave_at: 0,
            },
        }
    }
    /// Un cycle du processeur.
    pub fn clock(&mut self) -> f32 {
        match self.kind {
            24 | 26 => self.vrc6.clock(),
            69 => self.ay.clock(),
            20 => self.fds.clock(),
            19 if !self.muted => self.n163.clock(),
            85 => {
                self.divider += 1;
                if self.divider == 36 {
                    self.divider = 0;
                    self.level = if self.muted { 0.0 } else { self.vrc7.clock()[0] };
                }
                self.level
            }
            _ => 0.0,
        }
    }
}
