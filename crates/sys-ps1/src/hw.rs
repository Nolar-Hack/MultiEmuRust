//! Tout ce que le processeur voit : mémoires, horloges, transferts, et les puces.
//! Chaque puce note quand elle aura quelque chose à dire ; `events` les réveille.

use crate::{cd::Cd, gpu::Gpu, mdec::Mdec, sio::Sio, spu::Spu};
use emu_core::persist;

pub const CLOCK: u64 = 33_868_800;

#[derive(Clone, Copy)]
pub enum Irq { Vblank, Gpu, Cd, Dma, Timer0, Timer1, Timer2, Pad, Spu = 9 }

const LINE: usize = 0;
const TIMER: usize = 1;
const CD: usize = 2;
const PAD: usize = 3;
const SPU: usize = 4;
const DMA: usize = 5;

#[derive(Default, Clone, Copy)]
struct Timer { count: u32, mode: u32, target: u32, at: u64, part: u64 }
persist!(Timer { count, mode, target, at, part });

#[derive(Default, Clone, Copy)]
struct Channel { addr: u32, blocks: u32, control: u32, end: u64, left: u32 }
persist!(Channel { addr, blocks, control, end, left });

pub struct Hw {
    pub now: u64,
    pub next: u64,
    due: [u64; 6],
    /// Une interruption permise attend.
    pub irq: bool,
    stat: u32,
    mask: u32,
    pub ram: Vec<u8>,
    pub pad: Vec<u8>,
    pub bios: Vec<u8>,
    control: [u32; 9],
    cache: u32,
    timers: [Timer; 3],
    dma: [Channel; 7],
    dma_on: u32,
    dma_irq: u32,
    pub gpu: Gpu,
    pub spu: Spu,
    pub cd: Cd,
    pub mdec: Mdec,
    pub sio: Sio,
    /// Début de la ligne affichée, en fractions de cycle.
    line_at: u64,
    pub frame_done: bool,
    pub tty: Vec<u8>,
}
persist!(Hw { now, next, due, irq, stat, mask, ram, pad, control, cache, timers, dma, dma_on, dma_irq, gpu, spu, cd, mdec, sio, line_at });

macro_rules! word {
    ($m:expr, $a:expr, $n:literal, $t:ty) => { <$t>::from_le_bytes($m[$a..$a + $n].try_into().unwrap()) };
}

impl Hw {
    pub fn new(bios: Vec<u8>, cd: Cd, pal: bool) -> Self {
        let mut h = Self {
            now: 0, next: 0, due: [u64::MAX; 6], irq: false, stat: 0, mask: 0, ram: vec![0; 0x20_0000], pad: vec![0; 0x400], bios, control: [0; 9], cache: 0,
            timers: Default::default(), dma: Default::default(), dma_on: 0x0765_4321, dma_irq: 0,
            gpu: Gpu::new(pal), spu: Spu::default(), cd, mdec: Mdec::default(), sio: Sio::default(), line_at: 0, frame_done: false, tty: vec![],
        };
        (h.due[LINE], h.due[SPU]) = (1, 768);
        h.wake();
        h
    }


    fn wake(&mut self) {
        self.next = self.due.iter().copied().min().unwrap_or(0);
    }
    fn plan(&mut self, what: usize, at: u64) {
        self.due[what] = at;
        self.wake();
    }

    pub fn raise(&mut self, i: Irq) {
        self.stat |= 1 << i as u32;
        self.irq = self.stat & self.mask != 0;
    }

    #[cold]
    pub fn events(&mut self) {
        let now = self.now;
        if self.due[LINE] <= now { self.scanline() }
        if self.due[TIMER] <= now { self.sync_timers(); self.plan_timers() }
        if self.due[CD] <= now {
            self.cd.tick(now);
            self.cd_news();
        }
        if self.due[PAD] <= now {
            if self.sio.tick(now) { self.raise(Irq::Pad) }
            self.due[PAD] = self.sio.due;
        }
        if self.due[SPU] <= now {
            let from_cd = self.cd.sample();
            if self.spu.sample(from_cd) { self.raise(Irq::Spu) }
            self.due[SPU] += 768;
        }
        if self.due[DMA] <= now { self.dma_ends() }
        self.wake();
    }

    fn cd_news(&mut self) {
        if self.cd.take_irq() { self.raise(Irq::Cd) }
        self.due[CD] = self.cd.due;
        if self.dma[3].control >> 24 & 1 != 0 && self.dma[3].end == 0 { self.dma_go(3) }
        self.wake();
    }

    fn scanline(&mut self) {
        // Le chronomètre des lignes avance avant que l'image change.
        self.sync_timers();
        let (start, end) = self.gpu.next_line();
        self.line_at += self.gpu.line_time();
        self.due[LINE] = self.line_at >> 16;
        if self.timers[1].mode >> 8 & 1 != 0 && self.gate(1) { self.advance(1, 1) }
        let t0 = self.timers[0].mode;
        if t0 & 1 != 0 && matches!(t0 >> 1 & 3, 1 | 2) { self.timers[0].count = 0 }
        if start {
            self.raise(Irq::Vblank);
            self.frame_done = true;
            let m = self.timers[1].mode;
            if m & 1 != 0 && matches!(m >> 1 & 3, 1 | 2) { self.timers[1].count = 0 }
        }
        if start || end {
            for i in 0..2 {
                // Attendre un premier signal, puis compter librement.
                if (i == 0 || start) && self.timers[i].mode & 7 == 7 { self.timers[i].mode &= !1 }
            }
        }
        self.plan_timers();
    }

    // --- Chronomètres ---

    fn gate(&self, i: usize) -> bool {
        let m = self.timers[i].mode;
        if m & 1 == 0 { return true }
        match (i, m >> 1 & 3) {
            (1, 0) => !self.gpu.vblank,
            (1, 2) => self.gpu.vblank,
            (_, 3) => i != 2,
            (2, 0) => false,
            _ => true,
        }
    }
    /// Cycles par pas, en 65536es. Zéro : compté ailleurs.
    fn pace(&self, i: usize) -> u64 {
        let source = self.timers[i].mode >> 8 & 3;
        match i {
            0 if source & 1 != 0 => self.gpu.dot_time(),
            1 if source & 1 != 0 => 0,
            2 if source & 2 != 0 => 8 << 16,
            _ => 1 << 16,
        }
    }
    fn sync_timers(&mut self) {
        for i in 0..3 {
            let (pace, open) = (self.pace(i), self.gate(i));
            let t = &mut self.timers[i];
            let span = self.now - t.at;
            t.at = self.now;
            if pace == 0 || !open || span == 0 { continue }
            let all = (span << 16) + t.part;
            t.part = all % pace;
            self.advance(i, (all / pace) as u32);
        }
    }
    fn advance(&mut self, i: usize, mut n: u32) {
        let mut hit = false;
        let t = &mut self.timers[i];
        while n > 0 {
            // Il reste un pas sur la cible avant de repartir.
            if t.count == t.target && t.mode >> 3 & 1 != 0 {
                if t.target == 0 { t.mode |= 1 << 11; hit |= t.mode >> 4 & 1 != 0; break }
                (t.count, n) = (0, n - 1);
                continue;
            }
            let goal = if t.count < t.target { t.target } else { 0x1_0000 };
            let step = n.min(goal - t.count);
            (t.count, n) = (t.count + step, n - step);
            if t.count == t.target {
                t.mode |= 1 << 11;
                hit |= t.mode >> 4 & 1 != 0;
            }
            if t.count >= 0xFFFF && t.count != t.target || t.count == 0x1_0000 {
                if t.count == 0x1_0000 { t.count = 0 }
                t.mode |= 1 << 12;
                hit |= t.mode >> 5 & 1 != 0;
            }
        }
        if hit {
            let t = &mut self.timers[i];
            let was = t.mode >> 10 & 1 != 0;
            let fire = if t.mode >> 7 & 1 != 0 { t.mode ^= 1 << 10; was } else { true };
            if fire && (t.mode >> 6 & 1 != 0 || t.mode >> 16 & 1 == 0) {
                t.mode |= 1 << 16;
                self.raise([Irq::Timer0, Irq::Timer1, Irq::Timer2][i]);
            }
        }
    }
    fn plan_timers(&mut self) {
        let mut at = u64::MAX;
        for i in 0..3 {
            let (t, pace) = (self.timers[i], self.pace(i));
            if t.mode & 0x30 == 0 || pace == 0 || !self.gate(i) { continue }
            let goal = if t.mode >> 4 & 1 != 0 && t.count < t.target { t.target } else if t.mode >> 3 & 1 != 0 && t.mode >> 4 & 1 != 0 { t.target + 1 } else { 0x1_0000 };
            let left = goal.saturating_sub(t.count).max(1) as u64;
            at = at.min(self.now + ((left * pace - t.part.min(pace - 1)) >> 16).max(1));
        }
        self.due[TIMER] = at;
        self.wake();
    }

    // --- Transferts directs ---

    fn dma_write(&mut self, ch: usize, v: u32) {
        self.dma[ch].control = if ch == 6 { v & 0x5100_0000 | 2 } else { v & 0x7177_0703 };
        self.dma[ch].left = 0;
        self.dma[ch].end = 0;
        self.dma_go(ch);
    }
    fn dma_go(&mut self, ch: usize) {
        let c = self.dma[ch];
        let sync = c.control >> 9 & 3;
        if c.control >> 24 & 1 == 0 || c.end != 0 || self.dma_on >> (ch * 4 + 3) & 1 == 0 || sync == 0 && c.control >> 28 & 1 == 0 && c.left == 0 { return }
        let size = match c.blocks & 0xFFFF { 0 => 0x1_0000, n => n };
        let total = if sync == 1 { size * match c.blocks >> 16 { 0 => 0x1_0000, n => n } } else { size };
        let (out, step) = (c.control & 1 != 0, if c.control & 2 != 0 { 0u32.wrapping_sub(4) } else { 4 });
        let mut a = c.addr & 0xFF_FFFC;
        let mut time = total as u64;
        // Mots que la puce graphique avale d'une traite : la mémoire est prise, le processeur attend.
        let mut held = 0;
        match ch {
            6 => {
                for n in 0..total {
                    let v = if n + 1 == total { 0xFF_FFFF } else { a.wrapping_sub(4) & 0xFF_FFFF };
                    self.poke_ram(a, v);
                    a = a.wrapping_sub(4) & 0xFF_FFFC;
                }
            }
            2 if sync == 2 && out => {
                time = 0;
                // Une liste qui tourne en rond ne doit pas bloquer la console.
                for _ in 0..0x4_0000 {
                    let head = self.ram_word(a);
                    let n = head >> 24;
                    for k in 1..=n { let v = self.ram_word(a + k * 4); self.gpu.gp0(v) }
                    time += 6 + n as u64;
                    a = head & 0xFF_FFFF;
                    if a & 0x80_0000 != 0 { break }
                    a &= 0x1F_FFFC;
                }
                self.gpu.art.send();
                self.dma[2].addr = a;
                held = time;
                if self.gpu.take_irq() { self.raise(Irq::Gpu) }
                time += self.gpu.take_cost();
            }
            0 | 1 => {
                // Le décodeur vidéo prend et rend à son rythme.
                let mut left = if c.left > 0 { c.left } else { total };
                while left > 0 {
                    if ch == 0 {
                        if self.mdec.full() { break }
                        let v = self.ram_word(a);
                        self.mdec.push(v);
                    } else {
                        let Some(v) = self.mdec.pull() else { break };
                        self.poke_ram(a, v);
                    }
                    a = a.wrapping_add(step) & 0xFF_FFFC;
                    left -= 1;
                }
                self.dma[ch].addr = a;
                self.dma[ch].left = left;
                time = (total - left) as u64 * if ch == 0 { 1 } else { 9 };
                if left > 0 {
                    // Ce qui vient d'être pris libère peut-être l'autre sens.
                    if ch == 1 && left < c.left.max(total) && self.dma[0].left > 0 { self.dma_go(0); self.dma_go(1) }
                    return;
                }
            }
            _ => {
                if ch == 3 && !self.cd.has_data() { return }
                for _ in 0..total {
                    if out {
                        let v = self.ram_word(a);
                        match ch { 2 => self.gpu.gp0(v), 4 => self.spu.dma_write(v), _ => {} }
                    } else {
                        let v = match ch { 2 => self.gpu.read(), 3 => self.cd.read_word(), 4 => self.spu.dma_read(), _ => !0 };
                        self.poke_ram(a, v);
                    }
                    a = a.wrapping_add(step) & 0xFF_FFFC;
                }
                if ch == 2 { held = time; time += self.gpu.take_cost(); if self.gpu.take_irq() { self.raise(Irq::Gpu) } }
                if ch == 3 { time *= 24 }
                if ch == 4 {
                    time *= 4;
                    if self.spu.take_irq() { self.raise(Irq::Spu) }
                }
                if sync == 1 { self.dma[ch].addr = a }
            }
        }
        if sync == 1 { self.dma[ch].blocks &= 0xFFFF }
        self.dma[ch].control &= !(1 << 28);
        self.dma[ch].end = self.now + time.max(1);
        // Le processeur attend pendant les transferts d'un seul bloc.
        self.now += if sync == 0 && c.control >> 8 & 1 == 0 { time } else { held };
        let at = self.dma.iter().filter(|d| d.end != 0).map(|d| d.end).min().unwrap_or(u64::MAX);
        self.plan(DMA, at);
        match ch { 0 => self.dma_go(1), 1 if self.dma[0].left > 0 => self.dma_go(0), _ => {} }
    }
    fn dma_ends(&mut self) {
        let mut at = u64::MAX;
        for ch in 0..7 {
            let end = self.dma[ch].end;
            if end == 0 { continue }
            if end > self.now { at = at.min(end); continue }
            self.dma[ch].end = 0;
            self.dma[ch].control &= !(1 << 24);
            if self.dma_irq >> (16 + ch) & 1 != 0 { self.dma_flags(self.dma_irq | 1 << (24 + ch)) }
        }
        self.due[DMA] = at;
    }
    fn dma_flags(&mut self, v: u32) {
        let was = self.dma_irq >> 31;
        let on = v >> 15 & 1 != 0 || v >> 23 & 1 != 0 && v >> 24 & 0x7F & (v >> 16) != 0;
        self.dma_irq = v & 0x7FFF_FFFF | (on as u32) << 31;
        if on && was == 0 { self.raise(Irq::Dma) }
    }

    // --- Mémoires ---

    #[inline(always)]
    fn ram_word(&self, a: u32) -> u32 {
        let a = (a & 0x1F_FFFC) as usize;
        word!(self.ram, a, 4, u32)
    }
    #[inline(always)]
    fn poke_ram(&mut self, a: u32, v: u32) {
        let a = (a & 0x1F_FFFC) as usize;
        self.ram[a..a + 4].copy_from_slice(&v.to_le_bytes());
    }
    #[inline(always)]
    pub fn code(&mut self, a: u32) -> u32 {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 { self.ram_word(p) } else if p >= 0x1FC0_0000 { let a = (p & 0x7_FFFC) as usize; word!(self.bios, a, 4, u32) } else { self.code_elsewhere(p) }
    }
    #[cold]
    fn code_elsewhere(&mut self, p: u32) -> u32 {
        if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FC) as usize; word!(self.pad, a, 4, u32) } else { 0 }
    }
    /// Mot tel qu'il est, sans effet ni attente.
    pub fn peek32(&self, a: u32) -> u32 {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 { self.ram_word(p) } else if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FC) as usize; word!(self.pad, a, 4, u32) } else { 0 }
    }

    #[inline(always)]
    pub fn read32(&mut self, a: u32) -> u32 {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 {
            self.now += 4;
            return self.ram_word(p);
        }
        if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FC) as usize; return word!(self.pad, a, 4, u32) }
        if p >= 0x1FC0_0000 && a < 0xE000_0000 { self.now += 24; let a = (p & 0x7_FFFC) as usize; return word!(self.bios, a, 4, u32) }
        self.read_io(a, 4)
    }
    #[inline(always)]
    pub fn read16(&mut self, a: u32) -> u16 {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 {
            self.now += 4;
            let a = (p & 0x1F_FFFE) as usize;
            return word!(self.ram, a, 2, u16);
        }
        if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FE) as usize; return word!(self.pad, a, 2, u16) }
        if p >= 0x1FC0_0000 && a < 0xE000_0000 { self.now += 12; let a = (p & 0x7_FFFE) as usize; return word!(self.bios, a, 2, u16) }
        self.read_io(a, 2) as u16
    }
    #[inline(always)]
    pub fn read8(&mut self, a: u32) -> u8 {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 {
            self.now += 4;
            return self.ram[(p & 0x1F_FFFF) as usize];
        }
        if p >> 10 == 0x1F80_0000 >> 10 { return self.pad[(p & 0x3FF) as usize] }
        if p >= 0x1FC0_0000 && a < 0xE000_0000 { self.now += 6; return self.bios[(p & 0x7_FFFF) as usize] }
        self.read_io(a, 1) as u8
    }
    #[inline(always)]
    pub fn write32(&mut self, a: u32, v: u32) {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 { self.poke_ram(p, v) }
        else if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FC) as usize; self.pad[a..a + 4].copy_from_slice(&v.to_le_bytes()) }
        else { self.write_io(a, v, 4) }
    }
    #[inline(always)]
    pub fn write16(&mut self, a: u32, v: u32) {
        let p = a & 0x1FFF_FFFF;
        let b = (v as u16).to_le_bytes();
        if p < 0x80_0000 { let a = (p & 0x1F_FFFE) as usize; self.ram[a..a + 2].copy_from_slice(&b) }
        else if p >> 10 == 0x1F80_0000 >> 10 { let a = (p & 0x3FE) as usize; self.pad[a..a + 2].copy_from_slice(&b) }
        else { self.write_io(a, v, 2) }
    }
    #[inline(always)]
    pub fn write8(&mut self, a: u32, v: u32) {
        let p = a & 0x1FFF_FFFF;
        if p < 0x80_0000 { self.ram[(p & 0x1F_FFFF) as usize] = v as u8 }
        else if p >> 10 == 0x1F80_0000 >> 10 { self.pad[(p & 0x3FF) as usize] = v as u8 }
        else { self.write_io(a, v, 1) }
    }

    // --- Registres ---

    fn read_io(&mut self, full: u32, size: u32) -> u32 {
        if full == 0xFFFE_0130 { return self.cache }
        let p = full & 0x1FFF_FFFF;
        self.now += 3;
        let part = |v: u32| v >> ((p & 3) * 8);
        match p {
            0x1F80_1000..=0x1F80_1023 => part(self.control[(p as usize & 0x3F) / 4]),
            0x1F80_1060..=0x1F80_1063 => 0x0B88,
            0x1F80_1040..=0x1F80_105F => self.sio.read(p & 0x1F, self.now),
            0x1F80_1070..=0x1F80_1073 => part(self.stat),
            0x1F80_1074..=0x1F80_1077 => part(self.mask),
            0x1F80_1080..=0x1F80_10EF => {
                let c = &self.dma[(p as usize >> 4 & 15) - 8];
                part(match p >> 2 & 3 { 0 => c.addr, 1 => c.blocks, _ => c.control })
            }
            0x1F80_10F0..=0x1F80_10F3 => part(self.dma_on),
            0x1F80_10F4..=0x1F80_10F7 => part(self.dma_irq),
            0x1F80_1100..=0x1F80_112F => {
                self.sync_timers();
                let i = p as usize >> 4 & 3;
                match p >> 2 & 3 {
                    0 => self.timers[i].count & 0xFFFF,
                    1 => {
                        let m = self.timers[i].mode;
                        self.timers[i].mode &= !0x1800;
                        m & 0x1FFF
                    }
                    _ => self.timers[i].target,
                }
            }
            0x1F80_1800..=0x1F80_1803 => {
                self.now += 4;
                let v = (0..size).fold(0, |v, k| v | (self.cd.read(if p & 3 == 2 { 2 } else { p + k & 3 }) as u32) << (k * 8));
                self.cd_news();
                v
            }
            0x1F80_1810..=0x1F80_1813 => self.gpu.read(),
            0x1F80_1814..=0x1F80_1817 => part(self.gpu.status(self.now)),
            0x1F80_1820..=0x1F80_1823 => { let v = self.mdec.pull().unwrap_or(0); self.dma_go(0); v }
            0x1F80_1824..=0x1F80_1827 => part(self.mdec.status(self.dma[0].left > 0)),
            0x1F80_1C00..=0x1F80_1FFF => {
                self.now += 12;
                let lo = self.spu.read(p & 0x3FE) as u32;
                if size == 4 { lo | (self.spu.read(p & 0x3FE | 2) as u32) << 16 } else { lo >> ((p & 1) * 8) }
            }
            _ => !0,
        }
    }

    fn write_io(&mut self, full: u32, v: u32, size: u32) {
        if full == 0xFFFE_0130 { self.cache = v; return }
        let p = full & 0x1FFF_FFFF;
        self.now += 1;
        let v32 = v << ((p & 3) * 8);
        match p {
            0x1F80_1000..=0x1F80_1023 => self.control[(p as usize & 0x3F) / 4] = v32,
            0x1F80_1040..=0x1F80_105F => {
                self.sio.write(p & 0x1F, v, self.now);
                self.plan(PAD, self.sio.due);
            }
            0x1F80_1070..=0x1F80_1073 => { self.stat &= v32; self.irq = self.stat & self.mask != 0 }
            0x1F80_1074..=0x1F80_1077 => { self.mask = v32 & 0x7FF; self.irq = self.stat & self.mask != 0 }
            0x1F80_1080..=0x1F80_10EF => {
                let ch = (p as usize >> 4 & 15) - 8;
                match p >> 2 & 3 {
                    0 => self.dma[ch].addr = v32 & 0xFF_FFFF,
                    1 => self.dma[ch].blocks = match size { 4 => v, _ if p & 2 != 0 => self.dma[ch].blocks & 0xFFFF | v32, _ => self.dma[ch].blocks & 0xFFFF_0000 | v & 0xFFFF },
                    _ if size == 1 => { let k = (p & 3) * 8; let c = self.dma[ch].control & !(0xFF << k) | (v & 0xFF) << k; self.dma_write(ch, c) }
                    _ => self.dma_write(ch, v32),
                }
            }
            0x1F80_10F0..=0x1F80_10F3 => { self.dma_on = v32; (0..7).for_each(|c| self.dma_go(c)) }
            0x1F80_10F4..=0x1F80_10F7 => {
                let k = (p & 3) * 8;
                let whole = match size { 1 => self.dma_irq & 0xFF_FFFF & !(0xFF << k) | (v & 0xFF) << k, _ => v32 };
                // Le signal d'un canal éteint ne survit pas : sinon, celui que l'écran de démarrage a
                // laissé allumé réveille à tort le premier jeu qui active ce canal (Breath of Fire III).
                self.dma_flags(whole & 0xFF_803F | self.dma_irq & 0x7F00_0000 & !whole & whole << 8);
            }
            0x1F80_1100..=0x1F80_112F => {
                self.sync_timers();
                let t = &mut self.timers[p as usize >> 4 & 3];
                match p >> 2 & 3 {
                    0 => t.count = v & 0xFFFF,
                    1 => (t.mode, t.count, t.part) = (v & 0x3FF | 0x400, 0, 0),
                    _ => t.target = v & 0xFFFF,
                }
                self.plan_timers();
            }
            0x1F80_1800..=0x1F80_1803 => { self.cd.write(p & 3, v as u8, self.now); self.cd_news() }
            0x1F80_1810..=0x1F80_1813 => {
                self.gpu.gp0(v32);
                if self.gpu.take_irq() { self.raise(Irq::Gpu) }
            }
            0x1F80_1814..=0x1F80_1817 => { self.sync_timers(); self.gpu.gp1(v32); self.plan_timers() }
            0x1F80_1820..=0x1F80_1823 => { self.mdec.push(v32); self.dma_go(1) }
            0x1F80_1824..=0x1F80_1827 => self.mdec.control(v32),
            0x1F80_1C00..=0x1F80_1FFF => {
                self.spu.write(p & 0x3FE, v as u16);
                if size == 4 { self.spu.write(p & 0x3FE | 2, (v >> 16) as u16) }
                if self.spu.take_irq() { self.raise(Irq::Spu) }
            }
            0x1F80_2023 | 0x1F80_2080 => self.tty.push(v as u8),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un chronomètre qui tombe pile sur sa cible repart de zéro au pas suivant.
    #[test]
    fn a_timer_restarts_after_its_target() {
        let mut h = Hw::new(vec![0; 0x8_0000], Cd::new(None), false);
        h.timers[2] = Timer { target: 100, mode: 1 << 3, ..Default::default() };
        h.advance(2, 100);
        assert_eq!(h.timers[2].count, 100);
        h.advance(2, 1);
        assert_eq!(h.timers[2].count, 0);
        h.advance(2, 101 * 50 + 7);
        assert_eq!(h.timers[2].count, 7);
        h.timers[2] = Timer { count: 200, target: 100, mode: 1 << 3, ..Default::default() };
        h.advance(2, 0x1_0000 - 200 + 5);
        assert_eq!(h.timers[2].count, 5);
    }
}
