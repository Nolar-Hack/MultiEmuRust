//! Puce sonore : 24 voix, enveloppes, écho, et le son du disque par-dessus.

use emu_core::persist;
use std::sync::LazyLock;

/// Courbe de lissage entre deux échantillons.
static SMOOTH: LazyLock<[i16; 512]> = LazyLock::new(|| {
    use std::f64::consts::PI;
    let mut t = [0f64; 512];
    for n in 0..512 {
        let k = 0.5 + n as f64;
        let s = (PI * k * 2.048 / 1024.0).sin();
        let a = ((PI * k * 2.0 / 1023.0).cos() - 1.0) * 0.5;
        let b = ((PI * k * 4.0 / 1023.0).cos() - 1.0) * 0.08;
        t[511 - n] = s * (a + b + 1.0) / k;
    }
    let scale = 0x7F80 as f64 * 128.0 / t.iter().sum::<f64>();
    t.iter_mut().for_each(|v| *v *= scale);
    let mut out = [0; 512];
    for p in 0..128 {
        let four = [p, p + 256, 511 - p, 255 - p];
        let diff = (four.iter().map(|i| t[*i]).sum::<f64>() - 0x7F80 as f64) / 4.0;
        for i in four { out[i] = (t[i] - diff).round() as i16 }
    }
    out
});

fn amplify(s: i32, v: i32) -> i32 {
    ((s as i64 * v as i64) >> 15) as i32
}
fn clip(v: i32) -> i32 {
    v.clamp(-0x8000, 0x7FFF)
}

/// Pas d'une enveloppe : de combien, et tous les combien d'échantillons.
fn pace(rate: u32, down: bool, curved: bool, level: i32) -> (i32, u32) {
    let k = (rate & 3) as i32;
    let step = if down { -8 + k } else { 7 - k };
    let (mut step, mut every) = if rate < 48 { (step << (11 - (rate >> 2)), 0x8000u32) } else { (step, (0x8000 >> ((rate >> 2) - 11)).max(1)) };
    if curved {
        if down {
            step = amplify(step, level);
        } else if level > 0x6000 {
            if rate < 40 { step >>= 2 } else if rate >= 44 { every >>= 2 } else { step >>= 1; every >>= 1 }
        }
    }
    (step, 0x8000 / every.max(1))
}

#[derive(Default, Clone, Copy)]
struct Volume { set: u16, now: i32, moving: bool }
persist!(Volume { set, now, moving });

impl Volume {
    fn write(&mut self, v: u16) {
        self.set = v;
        self.moving = v >> 15 != 0;
        if !self.moving { self.now = (v << 1) as i16 as i32 }
    }
    fn tick(&mut self, clock: u32) {
        if !self.moving { return }
        let (down, negative, curved) = (self.set >> 13 & 1 != 0, self.set >> 12 & 1 != 0, self.set >> 14 & 1 != 0);
        let (step, every) = pace(self.set as u32 & 0x7F, if curved && down { true } else { down != negative }, curved, self.now);
        if clock & (every - 1) != 0 { return }
        let next = self.now + step;
        self.now = if !down { clip(next) } else if negative { next.clamp(-0x8000, 0) } else { next.max(0) };
        self.moving = if down { self.now != 0 } else { self.now != if negative { -0x8000 } else { 0x7FFF } };
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
#[repr(u8)]
enum Phase { #[default] Off, Attack, Decay, Sustain, Release }
impl emu_core::Persist for Phase {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        let mut v = *self as u8;
        v.persist(s);
        *self = match v { 1 => Phase::Attack, 2 => Phase::Decay, 3 => Phase::Sustain, 4 => Phase::Release, _ => Phase::Off };
    }
}

#[derive(Default, Clone, Copy)]
struct Voice {
    volume: [Volume; 2],
    rate: u16,
    start: u16,
    adsr: [u16; 2],
    phase: Phase,
    level: i32,
    at: u32,
    repeat: u32,
    fixed_repeat: bool,
    counter: u32,
    /// Les trois derniers du bloc d'avant, puis les 28 de celui-ci.
    samples: [i16; 31],
    loaded: bool,
    flags: u8,
    delay: u8,
    out: i32,
    end: bool,
}
persist!(Voice { volume, rate, start, adsr, phase, level, at, repeat, fixed_repeat, counter, samples, loaded, flags, delay, out, end });

impl Voice {
    fn decode(&mut self, ram: &[u8]) {
        static UP: [i32; 5] = [0, 60, 115, 98, 122];
        static DOWN: [i32; 5] = [0, 0, -52, -55, -60];
        let a = (self.at & 0x7_FFF0) as usize;
        let (head, flags) = (ram[a], ram[a + 1]);
        let (shift, filter) = (if head & 15 > 12 { 9 } else { head & 15 }, (head as usize >> 4 & 7).min(4));
        self.flags = flags;
        self.samples.copy_within(28.., 0);
        let (mut p, mut q) = (self.samples[2] as i32, self.samples[1] as i32);
        for i in 0..28 {
            let n = ram[a + 2 + i / 2] >> ((i & 1) * 4) & 15;
            let s = clip((((n as u16) << 12) as i16 as i32 >> shift) + (p * UP[filter] >> 6) + (q * DOWN[filter] >> 6));
            (q, p) = (p, s);
            self.samples[i + 3] = s as i16;
        }
        if flags & 4 != 0 && !self.fixed_repeat { self.repeat = self.at }
    }
    fn envelope(&mut self, clock: u32) {
        let [lo, hi] = self.adsr.map(|v| v as u32);
        let sustain = ((lo & 15) as i32 + 1) << 11;
        let (rate, down, curved, slow) = match self.phase {
            Phase::Off => return,
            Phase::Attack => (lo >> 8 & 0x7F, false, lo >> 15 != 0, 0x7F),
            Phase::Decay => ((lo >> 4 & 15) << 2, true, true, 0x7F),
            Phase::Sustain => (hi >> 6 & 0x7F, hi >> 14 & 1 != 0, hi >> 15 != 0, 0x7F),
            Phase::Release => ((hi & 31) << 2, true, hi >> 5 & 1 != 0, 0x7C),
        };
        if rate < 48 || rate & slow != slow {
            let (step, every) = pace(rate, down, curved, self.level);
            if clock & (every - 1) == 0 { self.level = (self.level + step).clamp(0, 0x7FFF) }
        }
        match self.phase {
            Phase::Attack if self.level >= 0x7FFF => self.phase = Phase::Decay,
            Phase::Decay if self.level < sustain => self.phase = Phase::Sustain,
            Phase::Release if self.level <= 0 => self.phase = Phase::Off,
            _ => {}
        }
    }
    fn key_on(&mut self) {
        *self = Self {
            volume: self.volume, rate: self.rate, start: self.start, adsr: self.adsr, repeat: self.repeat, end: self.end,
            at: (self.start as u32) << 3 & !15, delay: 4, counter: 0x1000, phase: Phase::Attack, ..Default::default()
        };
    }
}

pub struct Spu {
    pub ram: Vec<u8>,
    voices: [Voice; 24],
    /// Registres tels qu'écrits ; les voix ont en plus les leurs.
    regs: [u16; 0x200],
    main: [Volume; 2],
    on: u32,
    off: u32,
    control: u16,
    noise: [u32; 2],
    clock: u32,
    write_at: u32,
    irq: bool,
    raised: bool,
    capture: usize,
    echo: Echo,
    pub out: Vec<[f32; 2]>,
}
persist!(Spu { ram, voices, regs, main, on, off, control, noise, clock, write_at, irq, raised, capture, echo });

impl Default for Spu {
    fn default() -> Self {
        Self {
            ram: vec![0; 0x8_0000], voices: [Voice::default(); 24], regs: [0; 0x200], main: Default::default(), on: 0, off: 0, control: 0, noise: [0; 2], clock: 0,
            write_at: 0, irq: false, raised: false, capture: 0, echo: Echo::default(), out: vec![],
        }
    }
}

impl Spu {
    fn reg32(&self, r: usize) -> u32 { self.regs[r / 2] as u32 | (self.regs[r / 2 + 1] as u32) << 16 }

    fn touch(&mut self, a: u32) {
        if self.control >> 6 & 1 != 0 && self.control >> 15 != 0 && a & 0x7_FFF8 == (self.regs[0x1A4 / 2] as u32) << 3 && !self.irq { (self.irq, self.raised) = (true, true) }
    }
    pub fn take_irq(&mut self) -> bool { std::mem::take(&mut self.raised) }

    fn poke(&mut self, a: u32, v: u16) {
        self.touch(a);
        let a = (a & 0x7_FFFE) as usize;
        self.ram[a..a + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn peek(&mut self, a: u32) -> u16 {
        self.touch(a);
        let a = (a & 0x7_FFFE) as usize;
        u16::from_le_bytes([self.ram[a], self.ram[a + 1]])
    }
    fn push(&mut self, v: u16) {
        self.poke(self.write_at, v);
        self.write_at = self.write_at + 2 & 0x7_FFFF;
    }
    pub fn dma_write(&mut self, v: u32) {
        self.push(v as u16);
        self.push((v >> 16) as u16);
    }
    pub fn dma_read(&mut self) -> u32 {
        let a = self.write_at;
        self.write_at = a + 4 & 0x7_FFFF;
        self.peek(a) as u32 | (self.peek(a + 2) as u32) << 16
    }

    /// `r` : place du registre dans la puce.
    pub fn read(&mut self, r: u32) -> u16 {
        let r = r as usize & 0x3FE;
        match r {
            0..=0x17F => {
                let v = &self.voices[r >> 4];
                match r & 14 { 12 => v.level as u16, 14 => (v.repeat >> 3) as u16, _ => self.regs[r / 2] }
            }
            0x19C | 0x19E => (0..16).fold(0, |b, i| { let k = i + (r & 2) * 8; b | ((k < 24 && self.voices[k].end) as u16) << i }),
            0x1AA => self.control,
            0x1AE => {
                let mode = self.control >> 4 & 3;
                self.control & 0x3F | (self.irq as u16) << 6 | ((mode >= 2) as u16) << 7 | ((mode == 2) as u16) << 8 | ((mode == 3) as u16) << 9 | ((self.capture >= 0x200) as u16) << 11
            }
            0x1B8 | 0x1BA => self.main[r >> 1 & 1].now as u16,
            0x200..=0x25F => self.voices[r >> 2 & 31].volume[r >> 1 & 1].now as u16,
            _ => self.regs[r / 2],
        }
    }

    pub fn write(&mut self, r: u32, v: u16) {
        let r = r as usize & 0x3FE;
        self.regs[r / 2] = v;
        match r {
            0..=0x17F => {
                let o = &mut self.voices[r >> 4];
                match r & 14 {
                    0 | 2 => o.volume[r >> 1 & 1].write(v),
                    4 => o.rate = v,
                    6 => o.start = v,
                    8 | 10 => o.adsr[r >> 1 & 1] = v,
                    12 => o.level = v as i16 as i32,
                    _ => (o.repeat, o.fixed_repeat) = ((v as u32) << 3, true),
                }
            }
            0x180 | 0x182 => self.main[r >> 1 & 1].write(v),
            0x188 => self.on |= v as u32,
            0x18A => self.on |= (v as u32) << 16,
            0x18C => self.off |= v as u32,
            0x18E => self.off |= (v as u32) << 16,
            0x1A2 => self.echo.at = (v as u32) << 2,
            0x1A6 => self.write_at = (v as u32) << 3,
            0x1A8 => self.push(v),
            0x1AA => {
                self.control = v;
                if v >> 6 & 1 == 0 { self.irq = false }
            }
            _ => {}
        }
    }

    fn noise(&mut self) {
        // La hauteur du souffle suit deux réglages, l'un grossier, l'autre fin.
        static STEP: [u32; 4] = [0, 84, 140, 180];
        let (shift, step) = (self.control >> 10 & 15, STEP[self.control as usize >> 8 & 3]);
        let [level, mut count] = self.noise;
        count = count.wrapping_add(0x1_0000 + step);
        if count & 0xFFFF >= 210 { count = count.wrapping_add(0x1_0000 - step) }
        let limit = (0x8000 >> shift) << 16;
        if count >= limit {
            count %= limit;
            let bit = (level >> 15 ^ level >> 12 ^ level >> 11 ^ level >> 10 ^ 1) & 1;
            self.noise[0] = (level << 1 | bit) & 0xFFFF;
        }
        self.noise[1] = count;
    }

    /// Un échantillon ; vrai si le jeu voulait être prévenu.
    pub fn sample(&mut self, cd: [i32; 2]) -> bool {
        let smooth = &*SMOOTH;
        let (pitch, noise, echo) = (self.reg32(0x190), self.reg32(0x194), self.reg32(0x198));
        let watch = (self.control >> 6 & 1 != 0 && self.control >> 15 != 0 && !self.irq).then_some((self.regs[0x1A4 / 2] as u32) << 3);
        let (mut sum, mut wet, mut before, mut seen) = ([0; 2], [0; 2], 0, false);
        for (i, v) in self.voices.iter_mut().enumerate() {
            let bit = 1 << i;
            if v.delay > 0 {
                if v.delay == 4 { v.end = false }
                v.delay -= 1;
                v.out = 0;
            } else if v.phase != Phase::Off || watch.is_some() {
                if !v.loaded {
                    seen |= watch.is_some_and(|w| w & !15 == v.at & 0x7_FFF0);
                    v.decode(&self.ram);
                    v.loaded = true;
                }
                v.out = if v.level == 0 {
                    0
                } else {
                    let raw = if noise & bit != 0 {
                        self.noise[0] as i16 as i32
                    } else {
                        let (g, s) = ((v.counter >> 4 & 255) as usize, (v.counter >> 12) as usize);
                        let k = |i: usize, t: usize| smooth[t] as i32 * v.samples[s + i] as i32 >> 15;
                        k(0, 255 - g) + k(1, 511 - g) + k(2, 256 + g) + k(3, g)
                    };
                    amplify(raw, v.level)
                };
                v.envelope(self.clock);
                let mut step = v.rate as i32;
                if pitch & bit & !1 != 0 { step = amplify(v.rate as i16 as i32, clip(before) + 0x8000) & 0xFFFF }
                v.counter += (step as u32).min(0x3FFF);
                if v.counter >> 12 >= 28 {
                    v.counter -= 28 << 12;
                    v.loaded = false;
                    v.at = v.at + 16 & 0x7_FFFF;
                    if v.flags & 1 != 0 {
                        v.end = true;
                        v.at = v.repeat & !15;
                        if v.flags & 2 == 0 && noise & bit == 0 { (v.phase, v.level) = (Phase::Off, 0) }
                    }
                }
                for c in 0..2 {
                    let s = amplify(v.out, v.volume[c].now);
                    sum[c] += s;
                    if echo & bit != 0 { wet[c] += s }
                }
            } else {
                v.out = 0;
            }
            v.volume[0].tick(self.clock);
            v.volume[1].tick(self.clock);
            before = v.out;
            if self.off & bit != 0 && v.phase != Phase::Off { v.phase = Phase::Release }
            if self.on & bit != 0 { v.key_on() }
        }
        (self.on, self.off) = (0, 0);
        if self.control >> 14 != 3 { (sum, wet) = ([0; 2], [0; 2]) }
        self.noise();
        self.clock = self.clock.wrapping_add(1);

        if self.control & 1 != 0 {
            for c in 0..2 {
                let s = amplify(cd[c], self.regs[0x1B0 / 2 + c] as i16 as i32);
                sum[c] += s;
                if self.control >> 2 & 1 != 0 { wet[c] += s }
            }
        }
        // La puce garde une trace de quatre de ses sons ; certains jeux la relisent.
        let trace = [clip(cd[0]), clip(cd[1]), clip(self.voices[1].out), clip(self.voices[3].out)];
        for (i, s) in trace.into_iter().enumerate() {
            let a = i * 0x400 + self.capture;
            self.ram[a..a + 2].copy_from_slice(&(s as i16).to_le_bytes());
            seen |= watch.is_some_and(|w| w == a as u32 & !7);
        }
        self.capture = self.capture + 2 & 0x3FE;
        if seen { (self.irq, self.raised) = (true, true) }

        let back = self.echo.run(&mut self.ram, &self.regs, self.control >> 7 & 1 != 0, wet.map(clip));
        let mut out = [0.0; 2];
        for c in 0..2 {
            out[c] = clip(amplify(clip(sum[c] + back[c]), self.main[c].now)) as f32 / 32768.0;
            self.main[c].tick(self.clock);
        }
        self.out.push(out);
        self.take_irq()
    }
}

/// L'écho travaille à demi-vitesse dans la mémoire du son.
struct Echo { at: u32, down: [[i16; 64]; 2], up: [[i16; 32]; 2], pos: usize }
persist!(Echo { at, down, up, pos });
impl Default for Echo {
    fn default() -> Self { Self { at: 0, down: [[0; 64]; 2], up: [[0; 32]; 2], pos: 0 } }
}

static FIR: [i32; 20] = [-1, 2, -10, 35, -103, 266, -616, 1332, -2960, 10246, 10246, -2960, 1332, -616, 266, -103, 35, -10, 2, -1];

impl Echo {
    fn run(&mut self, ram: &mut [u8], regs: &[u16; 0x200], on: bool, dry: [i32; 2]) -> [i32; 2] {
        for c in 0..2 { self.down[c][self.pos & 63] = dry[c] as i16 }
        let odd = self.pos & 1 != 0;
        if odd { self.reflect(ram, regs, on) }
        let mut out = [0; 2];
        for c in 0..2 {
            let at = |i: usize| self.up[c][((self.pos + 64 - 39 & 63) / 2 + i) & 31] as i32;
            let s = if odd { at(9) } else { clip((0..20).map(|i| FIR[i] * at(i)).sum::<i32>() >> 14) };
            out[c] = amplify(s, regs[0x184 / 2 + c] as i16 as i32);
        }
        self.pos = self.pos + 1 & 63;
        out
    }

    fn reflect(&mut self, ram: &mut [u8], regs: &[u16; 0x200], on: bool) {
        let base = (regs[0x1A2 / 2] as u32) << 2;
        let now = self.at;
        let place = |a: u32| {
            let mut o = now + (a & 0x3_FFFF);
            if o >= 0x4_0000 { o += base }
            ((o & 0x3_FFFF) * 2) as usize
        };
        let r = |i: usize| regs[0x1C0 / 2 + i];
        let k = |i: usize| r(i) as i16 as i32;
        let get = |ram: &[u8], p: usize| i16::from_le_bytes([ram[p], ram[p + 1]]) as i32;
        let far = |i: usize| (r(i) as u32) << 2;
        let mut input = [0; 2];
        for c in 0..2 {
            let at = |i: usize| self.down[c][(self.pos + 64 - 39 + i) & 63] as i32;
            input[c] = clip(((0..20).map(|n| FIR[n] * at(n * 2)).sum::<i32>() + 0x4000 * at(19)) >> 15) * k(0x1E + c) >> 15;
        }
        for c in 0..2 {
            if on {
                // Murs : même côté puis côté opposé.
                for (from, to) in [(0x10 + c, 0xA + c), (0x18 + 1 - c, 0x12 + c)] {
                    let v = clip((get(ram, place(far(from))) * k(7) >> 15) + input[c]);
                    let p = place(far(to));
                    let prev = if p / 2 <= base as usize { 0x3_FFFF } else { p / 2 - 1 } * 2;
                    let old = get(ram, prev);
                    let keep = if k(2) == -0x8000 { if old == -0x8000 { 0 } else { old * -65536 } } else { old * (0x8000 - k(2)) };
                    let v = clip(((v * k(2) >> 14) + (keep >> 14)) >> 1) as i16;
                    ram[p..p + 2].copy_from_slice(&v.to_le_bytes());
                }
                let sum: i32 = [0xC, 0xE, 0x14, 0x16].iter().enumerate().map(|(n, i)| get(ram, place(far(i + c))) * k(3 + n) >> 14).sum();
                let v = clip(sum >> 1);
                let (m1, m2) = (far(0x1A + c), far(0x1C + c));
                let a = get(ram, place(m1.wrapping_sub(far(0))));
                let b = get(ram, place(m2.wrapping_sub(far(1))));
                let (g, h) = (k(8), k(9));
                let o1 = clip(v - (a * g >> 15)) as i16;
                let o2 = clip((g * v >> 15) - (a * (0x8000 ^ g) as i16 as i32 >> 15) - (b * h >> 15)) as i16;
                let (p1, p2) = (place(m1), place(m2));
                ram[p1..p1 + 2].copy_from_slice(&o1.to_le_bytes());
                ram[p2..p2 + 2].copy_from_slice(&o2.to_le_bytes());
            }
            self.up[c][self.pos / 2 & 31] = (get(ram, place(far(0x1A + c))) + get(ram, place(far(0x1C + c))) >> 1) as i16;
        }
        self.at = if now + 1 >= 0x4_0000 { base } else { now + 1 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_rises_plays_and_dies() {
        let mut s = Spu::default();
        // Un bloc qui tourne en rond, au plus fort.
        s.ram[0x1000..0x1010].copy_from_slice(&[0, 7, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77, 0x77]);
        for (r, v) in [(0x180, 0x3FFF), (0x182, 0x3FFF), (0x1AA, 0xC000), (0, 0x3FFF), (2, 0), (4, 0x1000), (6, 0x200), (8, 0x000F), (10, 0), (0x188, 1)] { s.write(r, v) }
        (0..2000).for_each(|_| { s.sample([0; 2]); });
        let [l, r] = s.out[1999];
        assert!(l > 0.8 && r == 0.0, "{l} {r}");
        s.write(0x18C, 1);
        (0..2000).for_each(|_| { s.sample([0; 2]); });
        assert_eq!(s.out[3999], [0.0; 2]);
    }
}
