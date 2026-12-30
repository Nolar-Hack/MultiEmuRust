//! Partie sonore du processeur Ricoh 2A03, cycle par cycle.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

pub static LENGTHS: [u8; 32] = [
    0x0a, 0xfe, 0x14, 0x02, 0x28, 0x04, 0x50, 0x06, 0xa0, 0x08, 0x3c, 0x0a, 0x0e, 0x0c, 0x1a, 0x0e,
    0x0c, 0x10, 0x18, 0x12, 0x30, 0x14, 0x60, 0x16, 0xc0, 0x18, 0x48, 0x1a, 0x10, 0x1c, 0x20, 0x1e,
];
static NOISE: [[u16; 16]; 2] = [
    [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068],
    [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778],
];
static DMC: [[u16; 16]; 2] = [
    [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54],
    [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50],
];
static FRAME: [[[u16; 6]; 2]; 2] = [
    [[7457, 7456, 7458, 7457, 1, 1], [7457, 7456, 7458, 7458, 7452, 1]],
    [[8313, 8314, 8312, 8313, 1, 1], [8313, 8314, 8312, 8320, 8312, 1]],
];

pub fn pulse_wave(duty: u8, step: u8) -> bool {
    [0x80u8, 0xC0, 0xF0, 0x3F][duty as usize] >> step & 1 != 0
}

/// Durée d'une note. Une écriture au moment du décompte n'agit qu'après.
#[derive(Default, Clone, Copy)]
struct Length {
    counter: u8,
    halt: bool,
    enable: bool,
    next_halt: Option2,
    next: Option2,
}
/// Présent, valeur.
type Option2 = [u8; 2];
persist!(Length { counter, halt, enable, next_halt, next });

impl Length {
    fn clock(&mut self) {
        if !self.halt {
            self.counter = self.counter.saturating_sub(1);
        }
        if std::mem::take(&mut self.next_halt[0]) != 0 {
            self.halt = self.next_halt[1] != 0;
        }
        if std::mem::take(&mut self.next[0]) != 0 && self.counter == 0 {
            self.counter = LENGTHS[self.next[1] as usize];
        }
    }
    fn enable(&mut self, on: bool) {
        self.enable = on;
        if !on {
            self.counter = 0;
        }
    }
    fn set_halt(&mut self, busy: bool, on: bool) {
        if busy { self.next_halt = [1, on as u8] } else { self.halt = on }
    }
    fn set(&mut self, busy: bool, v: u8) {
        if !self.enable {
        } else if busy {
            self.next = [1, v >> 3];
        } else {
            self.counter = LENGTHS[v as usize >> 3];
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Envelope {
    speed: u8,
    fixed: bool,
    pub looping: bool,
    pub reload: bool,
    counter: u8,
    decay: u8,
}
persist!(Envelope { speed, fixed, looping, reload, counter, decay });

impl Envelope {
    pub fn set(&mut self, v: u8) {
        (self.speed, self.fixed, self.looping) = (v & 15, v & 0x10 != 0, v & 0x20 != 0);
    }
    pub fn volume(&self) -> u8 {
        if self.fixed { self.speed } else { self.decay }
    }
    pub fn clock(&mut self) {
        if std::mem::take(&mut self.reload) {
            (self.decay, self.counter) = (15, self.speed + 1);
            return;
        }
        self.counter = self.counter.wrapping_sub(1);
        if self.counter == 0 {
            self.counter = self.speed + 1;
            if self.decay > 0 || self.looping {
                self.decay = self.decay.wrapping_sub(1) & 15;
            }
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Pulse {
    length: Length,
    envelope: Envelope,
    second: bool,
    shift: u8,
    down: bool,
    sweep_period: u8,
    sweep_counter: u8,
    sweep: bool,
    reload: bool,
    period: u16,
    counter: u16,
    duty: u8,
    step: u8,
}
persist!(Pulse { length, envelope, shift, down, sweep_period, sweep_counter, sweep, reload, period, counter, duty, step });

impl Pulse {
    fn write(&mut self, r: u16, v: u8, busy: bool) {
        match r {
            0 => {
                self.envelope.set(v);
                self.length.set_halt(busy, v & 0x20 != 0);
                self.duty = v >> 6;
            }
            1 => (self.shift, self.down, self.sweep_period, self.sweep, self.reload) = (v & 7, v & 8 != 0, v >> 4 & 7, v & 0x80 != 0, true),
            2 => self.period = self.period & 0x700 | v as u16,
            _ => {
                self.period = self.period & 0xFF | (v as u16 & 7) << 8;
                (self.step, self.envelope.reload) = (0, true);
                self.length.set(busy, v);
            }
        }
    }
    fn sweep(&mut self) {
        self.sweep_counter = self.sweep_counter.wrapping_sub(1);
        if self.sweep_counter == 0 {
            self.sweep_counter = self.sweep_period + 1;
            if self.sweep && self.shift > 0 && self.period > 8 {
                let d = self.period >> self.shift;
                if self.down {
                    // Le premier carré retire un de plus.
                    self.period = self.period.wrapping_sub(d + !self.second as u16) & 0x7FF;
                } else if self.period + d < 0x800 {
                    self.period += d;
                }
            }
        }
        if std::mem::take(&mut self.reload) {
            self.sweep_counter = self.sweep_period + 1;
        }
    }
    fn active(&self) -> bool {
        self.length.counter != 0 && (self.down || self.period + (self.period >> self.shift) < 0x800)
    }
    fn clock(&mut self) -> u8 {
        if !self.active() {
            return 0;
        }
        let out = if self.period >= 8 && pulse_wave(self.duty, self.step) { self.envelope.volume() } else { 0 };
        self.counter = self.counter.wrapping_sub(1);
        if self.counter == 0 {
            self.counter = (self.period + 1) * 2;
            self.step = self.step.wrapping_sub(1) & 7;
        }
        out
    }
}

#[derive(Default)]
struct Triangle {
    length: Length,
    linear: u8,
    linear_counter: u8,
    reload: bool,
    period: u16,
    counter: u16,
    step: u8,
}
persist!(Triangle { length, linear, linear_counter, reload, period, counter, step });
impl Triangle {
    fn linear(&mut self) {
        self.linear_counter = if self.reload { self.linear } else { self.linear_counter.saturating_sub(1) };
        self.reload &= self.length.halt;
    }
    fn active(&self) -> bool {
        self.length.counter != 0 && self.linear_counter != 0
    }
    fn clock(&mut self) -> u8 {
        let out = self.step & 15 ^ if self.step & 16 == 0 { 15 } else { 0 };
        if !self.active() {
            return out;
        }
        self.counter = self.counter.wrapping_sub(1);
        if self.counter == 0 {
            self.step = self.step + 1 & 31;
            self.counter = self.period + 1;
        }
        out
    }
}

#[derive(Default)]
struct Noise {
    length: Length,
    envelope: Envelope,
    period: u8,
    counter: u16,
    short: bool,
    lfsr: u16,
}
persist!(Noise { length, envelope, period, counter, short, lfsr });

#[derive(Default)]
pub struct Dmc {
    length: u16,
    counter: u16,
    irq: bool,
    period: u8,
    irq_on: bool,
    looping: bool,
    dac: u8,
    address_latch: u8,
    length_latch: u8,
    address: u16,
    bit: u8,
    buffered: bool,
    buffer: u8,
    playing: bool,
    sample: u8,
    delay: u8,
    /// Demande une lecture au processeur.
    pub request: bool,
}
persist!(Dmc {
    length, counter, irq, period, irq_on, looping, dac, address_latch, length_latch, address, bit, buffered, buffer,
    playing, sample, delay, request,
});
impl Dmc {
    pub fn address(&self) -> u16 {
        0x8000 | self.address
    }
    fn restart(&mut self) {
        self.address = 0x4000 + ((self.address_latch as u16) << 6);
        self.length = ((self.length_latch as u16) << 4) + 1;
    }
    pub fn fill(&mut self, v: u8) {
        (self.buffer, self.buffered) = (v, true);
        self.address = (self.address + 1) & 0x7FFF;
        self.length = self.length.wrapping_sub(1);
        if self.length == 0 {
            if self.looping { self.restart() } else { self.irq |= self.irq_on }
        }
    }
    fn clock(&mut self, pal: bool) -> u8 {
        let out = self.dac;
        self.counter -= 1;
        if self.counter == 0 {
            if self.playing {
                let v = self.dac.wrapping_add(if self.sample >> self.bit & 1 != 0 { 2 } else { 254 });
                if v & 0x80 == 0 {
                    self.dac = v;
                }
            }
            self.bit = self.bit + 1 & 7;
            if self.bit == 0 {
                self.playing = std::mem::take(&mut self.buffered);
                if self.playing {
                    self.sample = self.buffer;
                    self.request |= self.length > 0;
                }
            }
            self.counter = DMC[pal as usize][self.period as usize];
        }
        if self.delay > 0 {
            self.delay -= 1;
            self.request |= self.delay == 0;
        }
        out
    }
}

pub struct Apu {
    pulses: [Pulse; 2],
    triangle: Triangle,
    noise: Noise,
    pub dmc: Dmc,

    inhibit: bool,
    five: bool,
    irq: bool,
    step: u8,
    counter: u16,
    odd: bool,
    clear_irq: bool,
    restart: [bool; 2],

    pub pal: bool,
    /// Carrés, triangle, bruit, échantillons.
    pub volumes: [f32; 5],
    seen: [u8; 5],
    mixed: f32,
    /// Cycles à venir où rien ne change, et cycles passés ainsi sans les avoir encore comptés.
    idle: u16,
    passed: u16,
    changed: bool,
}
persist!(Apu { pulses, triangle, noise, dmc, inhibit, five, irq, step, counter, odd, clear_irq, restart });

/// Niveau analogique de deux carrés, puis des trois autres voix.
pub fn pulse_level(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { 95.88 / (8128.0 / v + 100.0) }
}

impl Apu {
    pub fn new(pal: bool) -> Self {
        let mut c = Self {
            pulses: Default::default(), triangle: Triangle { counter: 1, step: 16, ..Default::default() },
            noise: Noise { counter: 1, lfsr: 1, ..Default::default() },
            dmc: Dmc { counter: DMC[pal as usize][0], ..Default::default() }, inhibit: false, five: false, irq: false,
            step: 0, counter: FRAME[pal as usize][0][0], odd: true, clear_irq: false, restart: [false; 2], pal,
            volumes: [1.0; 5], seen: [0xFF; 5], mixed: 0.0, idle: 0, passed: 0, changed: true,
        };
        for (i, p) in c.pulses.iter_mut().enumerate() {
            (p.counter, p.sweep_counter, p.second) = (1, 1, i == 1);
        }
        c
    }
    pub fn irq(&self) -> bool {
        self.irq && !self.inhibit || self.dmc.irq
    }
    fn busy(&self) -> bool {
        self.counter == 1 && matches!(self.step, 1 | 4)
    }

    pub fn status(&mut self, open: u8) -> u8 {
        self.settle();
        self.clear_irq = true;
        let on = [
            self.pulses[0].length.counter > 0, self.pulses[1].length.counter > 0, self.triangle.length.counter > 0,
            self.noise.length.counter > 0, self.dmc.length > 0, open & 0x20 != 0, self.irq, self.dmc.irq,
        ];
        on.iter().enumerate().fold(0, |v, (i, b)| v | (*b as u8) << i)
    }

    pub fn write(&mut self, a: u16, v: u8) {
        self.settle();
        let busy = self.busy();
        let on = |b: u8| v >> b & 1 != 0;
        let (t, n, d) = (&mut self.triangle, &mut self.noise, &mut self.dmc);
        match a {
            0x4000..=0x4007 => self.pulses[a as usize >> 2 & 1].write(a & 3, v, busy),
            0x4008 => {
                t.linear = v & 0x7F;
                t.length.set_halt(busy, on(7));
            }
            0x400A => t.period = t.period & 0x700 | v as u16,
            0x400B => {
                (t.period, t.reload) = (t.period & 0xFF | (v as u16 & 7) << 8, true);
                t.length.set(busy, v);
            }
            0x400C => {
                n.envelope.set(v);
                n.length.set_halt(busy, on(5));
            }
            0x400E => (n.period, n.short) = (v & 15, on(7)),
            0x400F => {
                n.envelope.reload = true;
                n.length.set(busy, v);
            }
            0x4010 => {
                (d.period, d.looping, d.irq_on) = (v & 15, on(6), on(7));
                d.irq &= d.irq_on && !d.looping;
            }
            0x4011 => d.dac = v & 0x7F,
            0x4012 => d.address_latch = v,
            0x4013 => d.length_latch = v,
            0x4015 => {
                self.pulses[0].length.enable(on(0));
                self.pulses[1].length.enable(on(1));
                t.length.enable(on(2));
                n.length.enable(on(3));
                if !on(4) {
                    d.length = 0;
                } else if d.length == 0 {
                    d.restart();
                    if !d.buffered {
                        d.delay = if d.counter & 1 != 0 { 2 } else { 3 };
                    }
                }
                d.irq = false;
            }
            0x4017 => {
                (self.five, self.inhibit, self.restart[1]) = (on(7), on(6), true);
                self.irq &= !self.inhibit;
            }
            _ => {}
        }
    }

    fn quarter(&mut self) {
        self.pulses.iter_mut().for_each(|p| p.envelope.clock());
        self.triangle.linear();
        self.noise.envelope.clock();
    }
    fn half(&mut self) {
        for p in &mut self.pulses {
            p.length.clock();
            p.sweep();
        }
        self.triangle.length.clock();
        self.noise.length.clock();
        self.quarter();
    }
    fn reload(&mut self) {
        self.counter = FRAME[self.pal as usize][self.five as usize][self.step as usize];
    }
    fn frame(&mut self) {
        self.counter -= 1;
        self.odd = !self.odd;
        if !self.odd {
            if std::mem::take(&mut self.clear_irq) {
                self.irq = false;
            }
            if self.restart[0] {
                self.step = 0;
                self.reload();
                if self.five {
                    self.half();
                }
            }
            self.restart = [self.restart[1], false];
        }
        if self.counter != 0 {
            return;
        }
        let step = self.step;
        self.step = (step + 1) % 6;
        match step {
            0 | 2 => self.quarter(),
            1 => self.half(),
            3 => self.irq |= !self.five,
            4 => {
                self.half();
                self.irq |= !self.five;
            }
            _ => if !self.five { self.irq = !self.inhibit },
        }
        self.reload();
    }

    /// Un cycle du processeur.
    #[inline]
    pub fn clock(&mut self) -> f32 {
        if self.idle > 0 {
            self.idle -= 1;
            self.passed += 1;
            return self.mixed;
        }
        self.settle();
        self.full_clock();
        self.idle = self.quiet();
        self.mixed
    }
    /// Compte les cycles passés sans rien faire. À appeler avant de lire ou d'écrire un registre.
    pub fn settle(&mut self) {
        let n = std::mem::take(&mut self.passed);
        self.idle = 0;
        if n == 0 {
            return;
        }
        for p in self.pulses.iter_mut().filter(|p| p.active()) {
            p.counter = p.counter.wrapping_sub(n);
        }
        if self.triangle.active() {
            self.triangle.counter = self.triangle.counter.wrapping_sub(n);
        }
        if self.noise.length.counter > 0 {
            self.noise.counter -= n;
        }
        self.dmc.counter -= n;
        self.counter -= n;
        self.odd ^= n & 1 != 0;
    }
    /// Pendant combien de cycles chaque compteur ne fera que descendre.
    fn quiet(&self) -> u16 {
        if self.changed || self.clear_irq || self.restart != [false; 2] || self.dmc.delay > 0 {
            return 0;
        }
        let mut n = self.counter.min(self.dmc.counter);
        for p in self.pulses.iter().filter(|p| p.active()) {
            n = n.min(p.counter.wrapping_sub(1).saturating_add(1));
        }
        if self.triangle.active() {
            n = n.min(self.triangle.counter.wrapping_sub(1).saturating_add(1));
        }
        if self.noise.length.counter > 0 {
            n = n.min(self.noise.counter);
        }
        n - 1
    }
    fn full_clock(&mut self) {
        let restart = self.restart[0];
        let before = (self.pulses.map(|p| p.step), self.triangle.step, self.noise.lfsr, self.dmc.bit, self.step);
        let n = &mut self.noise;
        let mut noise = 0;
        if n.length.counter > 0 {
            noise = if n.lfsr & 1 != 0 { n.envelope.volume() } else { 0 };
            n.counter -= 1;
            if n.counter == 0 {
                let bit = (n.lfsr ^ n.lfsr >> if n.short { 6 } else { 1 }) & 1;
                n.lfsr = n.lfsr >> 1 | bit << 14;
                n.counter = NOISE[self.pal as usize][n.period as usize];
            }
        }
        let out = [self.pulses[0].clock(), self.pulses[1].clock(), self.triangle.clock(), noise, self.dmc.clock(self.pal)];
        self.frame();
        if out != self.seen {
            self.seen = out;
            let v: [f32; 5] = std::array::from_fn(|i| out[i] as f32 * self.volumes[i]);
            let rest = v[2] / 8227.0 + v[3] / 12241.0 + v[4] / 22638.0;
            self.mixed = pulse_level(v[0] + v[1]) + if rest == 0.0 { 0.0 } else { 159.79 / (100.0 + 1.0 / rest) };
        }
        // Ce qui vient d'avancer ne s'entend qu'au cycle suivant.
        self.changed = restart || before != (self.pulses.map(|p| p.step), self.triangle.step, self.noise.lfsr, self.dmc.bit, self.step);
    }
    /// Un volume a changé : le mélange est à refaire.
    pub fn remix(&mut self) {
        self.settle();
        self.changed = true;
        self.seen = [0xFF; 5];
    }
}
