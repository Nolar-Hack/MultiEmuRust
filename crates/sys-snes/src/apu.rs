//! Partie sonore : processeur SPC700, minuteries et puce S-DSP à huit voix.

use cpu_spc700::{Bus, Spc700};
use emu_core::persist;

pub const RATE: f64 = 32040.0;
/// Horloge de la puce, 32 temps de 24 cycles par échantillon.
pub const CLOCK: f64 = RATE * 768.0;
const IPL: &[u8; 64] = include_bytes!("firmware/ipl.rom");

#[derive(Default, Clone, Copy)]
struct Timer {
    /// 128 ou 16 cycles.
    period: u8,
    stage0: u8,
    stage1: bool,
    stage2: u8,
    stage3: u8,
    line: bool,
    enable: bool,
    target: u8,
}
persist!(Timer { period, stage0, stage1, stage2, stage3, line, enable, target });
impl Timer {
    fn step(&mut self, clocks: u8, on: bool) {
        self.stage0 += clocks;
        if self.stage0 >= self.period {
            self.stage0 -= self.period;
            self.stage1 = !self.stage1;
            self.edge(on);
        }
    }
    fn edge(&mut self, on: bool) {
        let level = self.stage1 && on;
        let fell = self.line && !level;
        self.line = level;
        if fell && self.enable {
            self.stage2 = self.stage2.wrapping_add(1);
            if self.stage2 == self.target {
                self.stage2 = 0;
                self.stage3 = self.stage3 + 1 & 15;
            }
        }
    }
    fn control(&mut self, on: bool) {
        if on && !self.enable {
            (self.stage2, self.stage3) = (0, 0);
        }
        self.enable = on;
    }
}

pub struct Smp {
    pub dsp: Dsp,
    /// Ports vus du processeur principal, puis du processeur sonore.
    pub to_cpu: [u8; 4],
    pub from_cpu: [u8; 4],
    /// Écrits par l'instruction en cours : valeur, et moment où elle devient visible.
    late: [u8; 4],
    late_at: [u32; 4],
    /// Écrits par le processeur principal, pas encore atteints : port, valeur, clocks restants.
    due: [f64; DUE],
    due_port: [u8; DUE],
    due_value: [u8; DUE],
    dues: u32,
    timers: [Timer; 3],
    test: u8,
    ipl: bool,
    address: u8,
    aux: [u8; 2],
    /// Page directe 1 : le registre de test ne s'écrit plus.
    locked: bool,
    clocks: u32,
    half: u32,
}
persist!(Smp { dsp, to_cpu, from_cpu, late, late_at, due, due_port, due_value, dues, timers, test, ipl, address, aux, locked, clocks, half });

/// Écritures en attente au plus : bien plus que n'en permet la durée d'une instruction.
const DUE: usize = 32;
/// Durée de la plus longue instruction sonore (12 cycles).
const LONGEST: f64 = 24.0;

impl Smp {
    /// Le processeur principal écrit un port `after` clocks après l'instant sonore présent.
    fn post(&mut self, port: usize, v: u8, after: f64) {
        if self.dues as usize == DUE {
            self.deliver();
        }
        let n = self.dues as usize;
        (self.due[n], self.due_port[n], self.due_value[n]) = (after, port as u8, v);
        self.dues += 1;
    }
    /// Remet la plus ancienne écriture en attente.
    fn deliver(&mut self) {
        self.from_cpu[self.due_port[0] as usize & 3] = self.due_value[0];
        self.due.copy_within(1.., 0);
        self.due_port.copy_within(1.., 0);
        self.due_value.copy_within(1.., 0);
        self.dues -= 1;
    }
    fn elapse(&mut self, clocks: u32) {
        let n = self.dues as usize;
        self.due[..n].iter_mut().for_each(|d| *d -= clocks as f64);
        while self.dues > 0 && self.due[0] <= 0.0 {
            self.deliver();
        }
    }
    fn timers_on(&self) -> bool {
        self.test & 9 == 8
    }
    fn wait(&mut self, a: Option<u16>, halve: u32) {
        let inner = match a {
            None => true,
            Some(a) => a & 0xFFF0 == 0xF0 || a >= 0xFFC0 && self.ipl,
        };
        let w = (self.test >> if inner { 6 } else { 4 } & 3) as usize;
        let clocks = [2, 4, 10, 20][w] >> halve;
        self.clocks += clocks;
        if self.dues > 0 {
            self.elapse(clocks);
        }
        self.half += clocks;
        while self.half >= 2 {
            self.half -= 2;
            self.dsp.tick();
        }
        let on = self.timers_on();
        let clocks = [2u8, 4, 8, 16][w] >> halve;
        self.timers.iter_mut().for_each(|t| t.step(clocks, on));
    }
    fn peek(&mut self, a: u16) -> u8 {
        match a {
            0xF0..=0xFF => self.io(a as usize & 15),
            0xFFC0.. if self.ipl => IPL[a as usize & 63],
            _ if self.test & 4 != 0 => 0x5A,
            _ => self.dsp.ram[a as usize],
        }
    }
    fn io(&mut self, r: usize) -> u8 {
        match r {
            2 => self.address,
            3 => self.dsp.regs[self.address as usize & 127],
            4..=7 => self.from_cpu[r - 4],
            8 | 9 => self.aux[r - 8],
            13.. => std::mem::take(&mut self.timers[r - 13].stage3),
            _ => 0,
        }
    }
}

impl Bus for Smp {
    fn read(&mut self, a: u16) -> u8 {
        if a & 0xFFFC == 0xF4 {
            self.wait(Some(a), 1);
            let v = self.peek(a);
            self.wait(Some(a), 1);
            return v;
        }
        self.wait(Some(a), 0);
        self.peek(a)
    }
    fn write(&mut self, a: u16, v: u8) {
        self.wait(Some(a), 0);
        if self.test & 6 == 2 {
            self.dsp.ram[a as usize] = v;
        }
        if a & 0xFFF0 != 0xF0 {
            return;
        }
        let r = a as usize & 15;
        match r {
            0 if !self.locked => {
                self.test = v;
                let on = self.timers_on();
                self.timers.iter_mut().for_each(|t| t.edge(on));
            }
            1 => {
                self.timers.iter_mut().enumerate().for_each(|(i, t)| t.control(v >> i & 1 != 0));
                if v & 0x10 != 0 { self.from_cpu[..2].fill(0) }
                if v & 0x20 != 0 { self.from_cpu[2..].fill(0) }
                self.ipl = v & 0x80 != 0;
            }
            2 => self.address = v,
            3 if self.address < 0x80 => self.dsp.write(self.address as usize, v),
            4..=7 => (self.late[r - 4], self.late_at[r - 4]) = (v, self.clocks),
            8 | 9 => self.aux[r - 8] = v,
            10..=12 => self.timers[r - 10].target = v,
            _ => {}
        }
    }
    fn idle(&mut self) {
        self.wait(None, 0);
    }
}

pub struct Apu {
    pub cpu: Spc700,
    pub smp: Smp,
    /// Retard sur le processeur principal, en cycles des deux horloges multipliés.
    lag: f64,
    ratio: f64,
}
persist!(Apu { cpu, smp, lag });

impl Apu {
    pub fn new(cpu_clock: f64) -> Self {
        let timer = |period| Timer { period, ..Timer::default() };
        let smp = Smp {
            dsp: Dsp::new(), to_cpu: [0; 4], from_cpu: [0; 4], late: [0; 4], late_at: [0; 4], due: [0.0; DUE], due_port: [0; DUE], due_value: [0; DUE], dues: 0, timers: [timer(128), timer(128), timer(16)], test: 0x0A, ipl: true,
            address: 0, aux: [0; 2], locked: false, clocks: 0, half: 0,
        };
        let cpu = Spc700 { pc: u16::from_le_bytes([IPL[62], IPL[63]]), ..Spc700::default() };
        Self { cpu, smp, lag: 0.0, ratio: CLOCK / 12.0 / cpu_clock }
    }
    /// Port lu par le processeur principal. L'instruction sonore en cours a déjà été
    /// exécutée en entier : ce qu'elle écrit n'apparaît qu'au bon cycle, sans quoi des
    /// jeux enverraient la suite avant que la donnée précédente soit lue.
    pub fn port(&self, i: usize) -> u8 {
        let s = &self.smp;
        let seen = s.late_at[i] != 0 && s.late_at[i] as f64 <= s.clocks as f64 + self.lag;
        if seen { s.late[i] } else { s.to_cpu[i] }
    }
    /// Rattrape le processeur principal, qui vient d'avancer de `clocks`.
    ///
    /// Une instruction ne se coupe pas : on ne lance que celles qui sont sûrement finies,
    /// pour que leurs lectures voient les écritures datées d'ici là.
    pub fn run(&mut self, clocks: u32) {
        self.lag += clocks as f64 * self.ratio;
        self.until(LONGEST);
    }
    /// Avant une lecture de port : rattrape tout, instruction en cours comprise.
    pub fn settle(&mut self) {
        self.until(0.0);
    }
    /// Écriture d'un port par le processeur principal, à l'instant présent.
    pub fn send(&mut self, i: usize, v: u8) {
        if self.lag > 0.0 { self.smp.post(i, v, self.lag) } else {
            while self.smp.dues > 0 { self.smp.deliver() }
            self.smp.from_cpu[i] = v;
        }
    }
    fn until(&mut self, rest: f64) {
        while self.lag > rest {
            self.smp.locked = self.cpu.p & 0x20 != 0;
            for i in 0..4 {
                if std::mem::take(&mut self.smp.late_at[i]) != 0 {
                    self.smp.to_cpu[i] = self.smp.late[i];
                }
            }
            self.smp.clocks = 0;
            self.cpu.step(&mut self.smp);
            self.lag -= self.smp.clocks as f64;
        }
    }
}

const RELEASE: u8 = 0;
const ATTACK: u8 = 1;
const DECAY: u8 = 2;
const SUSTAIN: u8 = 3;

#[derive(Clone, Copy, Default)]
struct Voice {
    volume: [i8; 2],
    pitch: u16,
    source: u8,
    adsr: [u8; 2],
    gain: u8,
    envx: u8,
    keyoff: bool,
    modulate: bool,
    noise: bool,
    echo: bool,

    buffer: [i16; 12],
    at: u8,
    /// Position dans les échantillons décodés, 4096 pour un.
    position: u32,
    block: u16,
    offset: u16,
    delay: u8,
    mode: u8,
    envelope: i32,
    hidden: i32,

    key: bool,
    on: bool,
    off: bool,
    l_modulate: bool,
    l_noise: bool,
    l_echo: bool,
    end: bool,
    looped: bool,
}
persist!(Voice { volume, pitch, source, adsr, gain, envx, keyoff, modulate, noise, echo, buffer, at, position, block, offset, delay, mode,
    envelope, hidden, key, on, off, l_modulate, l_noise, l_echo, end, looped });

#[derive(Clone, Copy, PartialEq)]
pub enum Smooth { Gauss, Linear, Off }

pub struct Dsp {
    pub ram: Vec<u8>,
    pub regs: [u8; 128],
    voices: [Voice; 8],
    beat: u8,
    counter: u16,
    sample: bool,
    reset: bool,
    mute: bool,
    volume: [i8; 2],
    output: [i32; 2],

    feedback: i8,
    echo_volume: [i8; 2],
    fir: [i8; 8],
    history: [[i16; 8]; 2],
    history_at: u8,
    page: u8,
    echo_delay: u16,
    readonly: bool,
    echo_in: [i32; 2],
    echo_out: [i32; 2],
    l_page: u8,
    l_readonly: bool,
    echo_address: u16,
    echo_offset: u16,
    echo_length: u16,

    noise_rate: u8,
    lfsr: u16,

    bank: u8,
    l_bank: u8,
    l_source: u8,
    directory: u16,
    next: u16,
    header: u8,
    byte: u8,

    l_adsr: u8,
    l_envx: u8,
    l_outx: u8,
    l_pitch: i32,
    out: i32,

    gauss: Vec<i32>,
    pub volumes: [f32; 8],
    pub echo_gain: f32,
    pub smooth: Smooth,
    /// Part de chaque voix dans l'échantillon en cours, réglages de volume compris.
    fix: [f32; 2],
    pub audio: Vec<[f32; 2]>,
}
persist!(Dsp { ram, regs, voices, beat, counter, sample, reset, mute, volume, output, feedback, echo_volume, fir, history, history_at, page,
    echo_delay, readonly, echo_in, echo_out, l_page, l_readonly, echo_address, echo_offset, echo_length, noise_rate, lfsr, bank, l_bank,
    l_source, directory, next, header, byte, l_adsr, l_envx, l_outx, l_pitch, out });

/// Nombre d'échantillons entre deux évolutions, et décalage de départ de chaque compteur.
const RATES: [u16; 32] = [
    0, 2048, 1536, 1280, 1024, 768, 640, 512, 384, 320, 256, 192, 160, 128, 96, 80, 64, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6, 5, 4, 3, 2, 1,
];
const OFFSETS: [u16; 3] = [536, 0, 1040];

fn clamp(v: i32) -> i32 {
    v.clamp(-32768, 32767)
}

impl Dsp {
    fn new() -> Self {
        let mut table = [0f64; 512];
        for n in 0..512 {
            use std::f64::consts::PI;
            let k = 0.5 + n as f64;
            let s = (PI * k * 1.280 / 1024.0).sin();
            let t = ((PI * k * 2.000 / 1023.0).cos() - 1.0) * 0.50;
            let u = ((PI * k * 4.000 / 1023.0).cos() - 1.0) * 0.08;
            table[511 - n] = s * (t + u + 1.0) / k;
        }
        let mut gauss = vec![0; 512];
        for p in 0..128 {
            let at = [p, p + 256, 511 - p, 255 - p];
            let scale = 2048.0 / at.iter().map(|i| table[*i]).sum::<f64>();
            at.iter().for_each(|i| gauss[*i] = (table[*i] * scale + 0.5) as i32);
        }
        Self {
            ram: vec![0; 0x10000], regs: [0; 128], voices: [Voice { offset: 1, ..Voice::default() }; 8], beat: 0, counter: 0, sample: true,
            reset: true, mute: true, volume: [0; 2], output: [0; 2], feedback: 0, echo_volume: [0; 2], fir: [0; 8], history: [[0; 8]; 2],
            history_at: 0, page: 0, echo_delay: 0, readonly: true, echo_in: [0; 2], echo_out: [0; 2], l_page: 0, l_readonly: false,
            echo_address: 0, echo_offset: 0, echo_length: 0, noise_rate: 0, lfsr: 0x4000, bank: 0, l_bank: 0, l_source: 0, directory: 0,
            next: 0, header: 0, byte: 0, l_adsr: 0, l_envx: 0, l_outx: 0, l_pitch: 0, out: 0, gauss, volumes: [1.0; 8], echo_gain: 1.0,
            smooth: Smooth::Gauss, fix: [0.0; 2], audio: vec![],
        }
    }

    fn write(&mut self, a: usize, v: u8) {
        self.regs[a] = v;
        let n = a >> 4;
        let bits = |f: &mut dyn FnMut(usize, bool)| (0..8).for_each(|i| f(i, v >> i & 1 != 0));
        let voice = &mut self.voices;
        match a & 15 {
            0 | 1 => voice[n].volume[a & 1] = v as i8,
            2 => voice[n].pitch = voice[n].pitch & 0x3F00 | v as u16,
            3 => voice[n].pitch = voice[n].pitch & 0xFF | (v as u16 & 0x3F) << 8,
            4 => voice[n].source = v,
            5 | 6 => voice[n].adsr[(a & 15) - 5] = v,
            7 => voice[n].gain = v,
            8 => self.l_envx = v,
            9 => self.l_outx = v,
            12 => match n {
                0 | 1 => self.volume[n] = v as i8,
                2 | 3 => self.echo_volume[n - 2] = v as i8,
                4 => bits(&mut |i, on| voice[i].key = on),
                5 => bits(&mut |i, on| voice[i].keyoff = on),
                6 => (self.noise_rate, self.readonly, self.mute, self.reset) = (v & 31, v & 0x20 != 0, v & 0x40 != 0, v & 0x80 != 0),
                _ => {
                    voice.iter_mut().for_each(|v| v.end = false);
                    self.regs[0x7C] = 0;
                }
            },
            13 => match n {
                0 => self.feedback = v as i8,
                2 => bits(&mut |i, on| voice[i].modulate = on && i > 0),
                3 => bits(&mut |i, on| voice[i].noise = on),
                4 => bits(&mut |i, on| voice[i].echo = on),
                5 => self.bank = v,
                6 => self.page = v,
                7 => self.echo_delay = v as u16 & 15,
                _ => {}
            },
            15 => self.fir[n] = v as i8,
            _ => {}
        }
    }

    fn word(&self, a: u16) -> u16 {
        u16::from_le_bytes([self.ram[a as usize], self.ram[a.wrapping_add(1) as usize]])
    }
    fn poll(&self, rate: usize) -> bool {
        rate != 0 && (self.counter + if rate >= 30 { 0 } else { OFFSETS[rate % 3] }).is_multiple_of(RATES[rate])
    }

    fn mix(&mut self, i: usize, c: usize) {
        let v = &self.voices[i];
        let amp = self.out * v.volume[c] as i32 >> 7;
        self.output[c] = clamp(self.output[c] + amp);
        self.fix[c] += amp as f32 * (self.volumes[i] - 1.0);
        if v.l_echo {
            self.echo_out[c] = clamp(self.echo_out[c] + amp);
        }
    }
    fn v1(&mut self, i: usize) {
        self.directory = ((self.l_bank as u16) << 8).wrapping_add((self.l_source as u16) << 2);
        self.l_source = self.voices[i].source;
    }
    fn v2(&mut self, i: usize) {
        let v = &self.voices[i];
        self.next = self.word(self.directory.wrapping_add(if v.delay == 0 { 2 } else { 0 }));
        self.l_adsr = v.adsr[0];
        self.l_pitch = v.pitch as i32 & 0xFF;
    }
    fn v3a(&mut self, i: usize) {
        self.l_pitch |= self.voices[i].pitch as i32 & !0xFF;
    }
    fn v3b(&mut self, i: usize) {
        let v = &self.voices[i];
        self.byte = self.ram[v.block.wrapping_add(v.offset) as usize];
        self.header = self.ram[v.block as usize];
    }
    fn v3c(&mut self, i: usize) {
        let v = &mut self.voices[i];
        if v.l_modulate {
            self.l_pitch = (self.l_pitch + ((self.out >> 5) * self.l_pitch >> 10)) & 0x7FFF;
        }
        if v.delay > 0 {
            if v.delay == 5 {
                (v.block, v.offset, v.at) = (self.next, 1, 0);
                self.header = 0;
            }
            (v.envelope, v.hidden) = (0, 0);
            v.delay -= 1;
            v.position = if v.delay & 3 != 0 { 0x4000 } else { 0 };
            self.l_pitch = 0;
        }
        let v = self.voices[i];
        let raw = if v.l_noise { (self.lfsr << 1) as i16 as i32 } else { self.interpolate(&v) };
        self.out = raw * v.envelope >> 11 & !1;
        let v = &mut self.voices[i];
        v.envx = (v.envelope >> 4) as u8;
        if self.reset || self.header & 3 == 1 {
            (v.mode, v.envelope) = (RELEASE, 0);
        }
        if self.sample {
            if v.off {
                v.mode = RELEASE;
            }
            if v.on {
                (v.delay, v.mode) = (5, ATTACK);
            }
        }
        if v.delay == 0 {
            self.envelope(i);
        }
    }
    fn v3(&mut self, i: usize) {
        self.v3a(i);
        self.v3b(i);
        self.v3c(i);
    }
    fn v4(&mut self, i: usize) {
        self.voices[i].looped = false;
        if self.voices[i].position >= 0x4000 {
            self.decode(i);
            let v = &mut self.voices[i];
            v.offset += 2;
            if v.offset >= 9 {
                v.block = v.block.wrapping_add(9);
                if self.header & 1 != 0 {
                    v.block = self.next;
                    v.looped = true;
                }
                v.offset = 1;
            }
        }
        let v = &mut self.voices[i];
        v.position = ((v.position & 0x3FFF) + self.l_pitch as u32).min(0x7FFF);
        self.mix(i, 0);
    }
    fn v5(&mut self, i: usize) {
        self.mix(i, 1);
        let v = &mut self.voices[i];
        v.end = (v.end || v.looped) && v.delay != 5;
    }
    fn v6(&mut self) {
        self.l_outx = (self.out >> 8) as u8;
    }
    fn v7(&mut self, i: usize) {
        self.regs[0x7C] = self.voices.iter().enumerate().fold(0, |r, (n, v)| r | (v.end as u8) << n);
        self.l_envx = self.voices[i].envx;
    }
    fn v8(&mut self, i: usize) {
        self.regs[i << 4 | 9] = self.l_outx;
    }
    fn v9(&mut self, i: usize) {
        self.regs[i << 4 | 8] = self.l_envx;
    }

    fn interpolate(&self, v: &Voice) -> i32 {
        let at = v.at as usize + (v.position >> 12) as usize;
        let s = |n: usize| v.buffer[(at + n) % 12] as i32;
        let f = (v.position >> 4 & 0xFF) as usize;
        match self.smooth {
            Smooth::Gauss => {
                let g = &self.gauss;
                let sum = (g[255 - f] * s(0) >> 11) + (g[511 - f] * s(1) >> 11) + (g[256 + f] * s(2) >> 11);
                clamp(sum as i16 as i32 + (g[f] * s(3) >> 11)) & !1
            }
            Smooth::Linear => s(1) + ((s(2) - s(1)) * f as i32 >> 8) & !1,
            Smooth::Off => s(1) & !1,
        }
    }

    fn envelope(&mut self, i: usize) {
        let adsr = self.l_adsr;
        let v = &mut self.voices[i];
        let mut e = v.envelope;
        if v.mode == RELEASE {
            v.envelope = (e - 8).max(0);
            return;
        }
        let mut data = v.adsr[1];
        let rate;
        if adsr & 0x80 != 0 {
            if v.mode >= DECAY {
                e -= 1;
                e -= e >> 8;
                rate = if v.mode == DECAY { (adsr >> 4 & 7) * 2 + 16 } else { data & 31 };
            } else {
                rate = (adsr & 15) * 2 + 1;
                e += if rate < 31 { 0x20 } else { 0x400 };
            }
        } else {
            data = v.gain;
            let mode = data >> 5;
            if mode < 4 {
                e = (data as i32) << 4;
                rate = 31;
            } else {
                rate = data & 31;
                match mode {
                    4 => e -= 0x20,
                    5 => {
                        e -= 1;
                        e -= e >> 8;
                    }
                    _ => e += if mode == 7 && v.hidden as u32 >= 0x600 { 8 } else { 0x20 },
                }
            }
        }
        if e >> 8 == (data >> 5) as i32 && v.mode == DECAY {
            v.mode = SUSTAIN;
        }
        v.hidden = e;
        if e as u32 > 0x7FF {
            e = if e < 0 { 0 } else { 0x7FF };
            if v.mode == ATTACK {
                v.mode = DECAY;
            }
        }
        if self.poll(rate as usize) {
            self.voices[i].envelope = e;
        }
    }

    /// Décode quatre échantillons compressés.
    fn decode(&mut self, i: usize) {
        let v = &mut self.voices[i];
        let low = self.ram[v.block.wrapping_add(v.offset).wrapping_add(1) as usize];
        let mut nibbles = u16::from_be_bytes([self.byte, low]);
        let (filter, scale) = (self.header >> 2 & 3, self.header >> 4);
        for _ in 0..4 {
            let mut s = (nibbles as i16 >> 12) as i32;
            nibbles <<= 4;
            s = if scale <= 12 { s << scale >> 1 } else { s & !0x7FF };
            let old = |n: usize| v.buffer[(v.at as usize + 12 - n) % 12] as i32;
            let (p1, p2) = (old(1), old(2) >> 1);
            s += match filter {
                0 => 0,
                1 => (p1 >> 1) + (-p1 >> 5),
                2 => p1 - p2 + (p2 >> 4) + (p1 * -3 >> 6),
                _ => p1 - p2 + (p1 * -13 >> 7) + (p2 * 3 >> 4),
            };
            v.buffer[v.at as usize] = (clamp(s) << 1) as i16;
            v.at = (v.at + 1) % 12;
        }
    }

    fn fir(&self, c: usize, i: usize) -> i32 {
        self.history[c][(self.history_at as usize + i + 1) & 7] as i32 * self.fir[i] as i32 >> 6
    }
    fn echo_read(&mut self, c: usize) {
        let s = self.word(self.echo_address.wrapping_add(c as u16 * 2)) as i16;
        self.history[c][self.history_at as usize] = s >> 1;
    }
    fn echo_write(&mut self, c: usize) {
        if !self.l_readonly {
            let a = self.echo_address.wrapping_add(c as u16 * 2);
            let [low, high] = (self.echo_out[c] as i16).to_le_bytes();
            self.ram[a as usize] = low;
            self.ram[a.wrapping_add(1) as usize] = high;
        }
        self.echo_out[c] = 0;
    }
    /// Sortie d'un côté, et la même avec les volumes réglés par le joueur.
    fn side(&self, c: usize) -> (i32, f32) {
        let main = (self.output[c] * self.volume[c] as i32 >> 7) as i16 as i32;
        let echo = (self.echo_in[c] * self.echo_volume[c] as i32 >> 7) as i16 as i32;
        let fix = self.fix[c] * self.volume[c] as f32 / 128.0 + echo as f32 * (self.echo_gain - 1.0);
        (clamp(main + echo), fix)
    }

    /// Un des 32 temps d'un échantillon.
    pub fn tick(&mut self) {
        let beat = self.beat;
        self.beat = beat + 1 & 31;
        match beat {
            // Les huit voix se suivent, décalées de trois temps.
            0 => {
                self.v5(0);
                self.v2(1);
            }
            1 => {
                self.v6();
                self.v3(1);
            }
            2..=21 => {
                let i = beat as usize / 3;
                match beat % 3 {
                    2 => {
                        // La première voix prépare déjà l'échantillon suivant.
                        let next = i + 3;
                        if next >= 8 && i >= 5 { self.v1(next - 8) }
                        self.v7(i);
                        self.v4(i + 1);
                        if next < 8 { self.v1(next) }
                    }
                    0 => {
                        self.v8(i - 1);
                        self.v5(i);
                        self.v2(if i == 7 { 0 } else { i + 1 });
                    }
                    _ => {
                        self.v9(i - 1);
                        self.v6();
                        self.v3(i + 1);
                    }
                }
            }
            22 => {
                self.v3a(0);
                self.v9(6);
                self.v6();
                self.history_at = self.history_at + 1 & 7;
                self.echo_address = ((self.l_page as u16) << 8).wrapping_add(self.echo_offset);
                self.echo_read(0);
                self.echo_in = [self.fir(0, 0), self.fir(1, 0)];
            }
            23 => {
                self.v7(7);
                for c in 0..2 {
                    self.echo_in[c] += self.fir(c, 1) + self.fir(c, 2);
                }
                self.echo_read(1);
            }
            24 => {
                self.v8(7);
                for c in 0..2 {
                    self.echo_in[c] += self.fir(c, 3) + self.fir(c, 4) + self.fir(c, 5);
                }
            }
            25 => {
                self.v3b(0);
                self.v9(7);
                for c in 0..2 {
                    let s = (self.echo_in[c] + self.fir(c, 6)) as i16 as i32 + self.fir(c, 7) as i16 as i32;
                    self.echo_in[c] = clamp(s) & !1;
                }
            }
            26 => {
                let left = self.side(0);
                (self.output[0], self.fix[0]) = left;
                for c in 0..2 {
                    let s = self.echo_out[c] + (self.echo_in[c] * self.feedback as i32 >> 7) as i16 as i32;
                    self.echo_out[c] = clamp(s) & !1;
                }
            }
            27 => {
                let (right, fix) = self.side(1);
                let out = if self.mute { [0.0; 2] } else { [self.output[0] as f32 + self.fix[0], right as f32 + fix] };
                self.audio.push(out.map(|v| v / 32768.0));
                (self.output, self.fix) = ([0; 2], [0.0; 2]);
                self.voices.iter_mut().for_each(|v| v.l_modulate = v.modulate);
            }
            28 => {
                self.voices.iter_mut().for_each(|v| (v.l_noise, v.l_echo) = (v.noise, v.echo));
                self.l_bank = self.bank;
                self.l_readonly = self.readonly;
            }
            29 => {
                self.sample = !self.sample;
                if self.sample {
                    self.voices.iter_mut().for_each(|v| v.key &= !v.on);
                }
                self.l_page = self.page;
                if self.echo_offset == 0 {
                    self.echo_length = self.echo_delay << 11;
                }
                self.echo_offset += 4;
                if self.echo_offset >= self.echo_length {
                    self.echo_offset = 0;
                }
                self.echo_write(0);
                self.l_readonly = self.readonly;
            }
            30 => {
                if self.sample {
                    self.voices.iter_mut().for_each(|v| (v.on, v.off) = (v.key, v.keyoff));
                }
                if self.counter == 0 {
                    self.counter = 0x7800;
                }
                self.counter -= 1;
                if self.poll(self.noise_rate as usize) {
                    let f = (self.lfsr << 13 ^ self.lfsr << 14) & 0x4000;
                    self.lfsr = f | self.lfsr >> 1;
                }
                self.v3c(0);
                self.echo_write(1);
            }
            _ => {
                self.v4(0);
                self.v1(2);
            }
        }
    }
}
