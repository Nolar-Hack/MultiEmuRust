//! Tout ce qui entoure le processeur : bus, transferts, minuteries, interruptions.

use crate::{apu::Apu, cart::Cart, ppu::Ppu};
use cpu_arm7tdmi::{BYTE, Bus, FETCH, HALF, WORD};
use emu_core::{Persist, StateIo, persist};

pub const LINE: u64 = 1232;
pub const LINES: u32 = 228;

const VBLANK: u16 = 1;
const HBLANK: u16 = 2;
const VCOUNT: u16 = 4;
const TIMER: u16 = 8;
const SERIAL: u16 = 0x80;
const DMA: u16 = 0x100;
const KEYPAD: u16 = 0x1000;
const GAMEPAK: u16 = 0x2000;

#[derive(Default, Clone, Copy)]
struct Channel {
    active: bool,
    ready_at: u64,
    source: u32,
    target: u32,
    length: u32,
    control: u16,
    now_source: u32,
    now_target: u32,
    now_length: u32,
    data: u32,
}
persist!(Channel { active, ready_at, source, target, length, control, now_source, now_target, now_length, data });
impl Channel {
    fn enabled(&self) -> bool {
        self.control & 0x8000 != 0
    }
    fn timing(&self) -> u16 {
        self.control >> 12 & 3
    }
}
/// Largeur utile des adresses et de la longueur de chaque canal.
const SOURCE: [u32; 4] = [0x07FF_FFFF, 0x0FFF_FFFF, 0x0FFF_FFFF, 0x0FFF_FFFF];
const TARGET: [u32; 4] = [0x07FF_FFFF, 0x07FF_FFFF, 0x07FF_FFFF, 0x0FFF_FFFF];
const LENGTH: [u32; 4] = [0x3FFF, 0x3FFF, 0x3FFF, 0xFFFF];

#[derive(Default, Clone, Copy)]
struct Timer {
    /// Compte atteint à l'instant `since`.
    count: u16,
    since: u64,
    reload: u16,
    shift: u8,
    cascade: bool,
    irq: bool,
    enable: bool,
    pending: bool,
    due: u64,
    new_reload: [Option8; 2],
    new_control: Option8,
}
persist!(Timer { count, since, reload, shift, cascade, irq, enable, pending, due, new_reload, new_control });
/// Octet en attente.
#[derive(Default, Clone, Copy)]
struct Option8(bool, u8);
impl Persist for Option8 {
    fn persist(&mut self, s: &mut StateIo) {
        self.0.persist(s);
        self.1.persist(s);
    }
}
impl Timer {
    fn ticks(&self, t: u64) -> u64 {
        t.next_multiple_of(1 << self.shift) >> self.shift
    }
    fn running(&self) -> bool {
        self.enable && !self.cascade
    }
    fn at(&self, t: u64) -> u16 {
        if self.running() { self.count.wrapping_add((self.ticks(t) - self.ticks(self.since)) as u16) } else { self.count }
    }
    fn settle(&mut self, t: u64) {
        self.count = self.at(t);
        self.since = t;
    }
    fn plan(&mut self) {
        self.due = if self.running() { (self.ticks(self.since) + 0xFFFF - self.count as u64) << self.shift } else { u64::MAX };
    }
}

/// Lecture anticipée de la cartouche.
#[derive(Default)]
struct Prefetch {
    addr: u32,
    load: u32,
    wait: u32,
    stopped: bool,
    ahead: bool,
}
persist!(Prefetch { addr, load, wait, stopped, ahead });

/// Ce qui arrive à des moments précis de chaque ligne.
const STEPS: usize = 9;

pub struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    pub now: u64,
    next: u64,
    /// Début de la ligne en cours, et prochaine étape de cette ligne.
    line_at: u64,
    phase: usize,
    pub vcount: u32,
    pub frame_done: bool,
    status: u16,
    vcompare: u8,
    capture: bool,
    /// Moment où la ligne est dessinée.
    pub draw_at: u32,

    pub bios: Vec<u8>,
    bios_bus: u32,
    iwram: Vec<u8>,
    ewram: Vec<u8>,
    iwram_bus: u32,
    mdr: u32,
    fetch_at: u32,

    pub cart: Cart,
    pub ppu: Ppu,
    pub apu: Apu,

    enable: [u16; 2],
    flags: [u16; 2],
    master: [bool; 2],
    sync: bool,
    line: bool,
    settle: u8,

    dma: [Channel; 4],
    dma_any: bool,
    dma_active: bool,
    dma_burst: bool,
    dma_channel: u8,
    dma_write: bool,
    stalling: bool,
    locked: bool,

    timers: [Timer; 4],
    timers_busy: bool,

    waitcnt: u16,
    waits: [[u32; 2]; 8],
    pub fast_rom: bool,
    ewram_wait: u32,
    memcnt: [u8; 4],
    prefetch: Prefetch,

    pub keys: u16,
    keycnt: u16,
    key_irq: bool,
    pub key_met: bool,
    serial: Vec<u8>,
    pub halted: bool,
    pub stopped: bool,
    booted: bool,
}
impl Persist for Hw {
    fn persist(&mut self, s: &mut StateIo) {
        macro_rules! all { ($($f:ident)*) => { $(self.$f.persist(s);)* } }
        all!(now next line_at phase vcount frame_done status vcompare capture bios_bus iwram ewram iwram_bus mdr fetch_at cart ppu apu
            enable flags master sync line settle dma dma_any dma_active dma_burst dma_channel dma_write stalling locked timers timers_busy
            waitcnt waits ewram_wait memcnt prefetch keys keycnt key_irq key_met serial halted stopped booted);
    }
}

impl Hw {
    pub fn new(cart: Cart, bios: Vec<u8>) -> Self {
        let mut h = Self {
            cheats: Default::default(),
            now: 0, next: 0, line_at: 0, phase: 0, vcount: 0, frame_done: false, status: 0, vcompare: 0, capture: false, draw_at: 46,
            bios, bios_bus: 0, iwram: vec![0; 0x8000], ewram: vec![0; 0x4_0000], iwram_bus: 0, mdr: 0, fetch_at: 0,
            cart, ppu: Ppu::new(), apu: Apu::new(),
            enable: [0; 2], flags: [0; 2], master: [false; 2], sync: false, line: false, settle: 0,
            dma: [Channel::default(); 4], dma_any: false, dma_active: false, dma_burst: false, dma_channel: 0, dma_write: false, stalling: false, locked: false,
            timers: [Timer { due: u64::MAX, ..Timer::default() }; 4], timers_busy: false,
            waitcnt: 0, waits: [[0; 2]; 8], fast_rom: false, ewram_wait: 3, memcnt: [0x20, 0, 0, 0x0D],
            prefetch: Prefetch { wait: 1, stopped: true, ..Prefetch::default() },
            keys: 0, keycnt: 0, key_irq: false, key_met: false, serial: vec![0; 0x40], halted: false, stopped: false, booted: false,
        };
        h.set_waits();
        h
    }
    /// État laissé par l'écran d'accueil.
    pub fn after_boot(&mut self) {
        self.booted = true;
        // Quand le logo s'efface, l'écran en est là ; Polarium Advance compte dessus.
        self.vcount = 126;
        self.bios_bus = 0xE129_F000;
        self.apu.set_bias(0x200);
        self.serial[0x15] = 0x80;
        for a in [0x20, 0x26, 0x30, 0x36] {
            self.ppu.write(a + 1, 1);
        }
        self.ppu.write(0, 0x80);
    }
    /// Écrit une valeur de code de triche en mémoire de travail.
    pub fn poke(&mut self, p: emu_core::cheat::Patch) {
        let ram = if p.addr >> 24 == 2 { &mut self.ewram } else { &mut self.iwram };
        let a = p.addr as usize & (ram.len() - 1);
        if p.wide {
            ram[a & !1..][..2].copy_from_slice(&p.value.to_le_bytes());
        } else {
            ram[a] = p.value as u8;
        }
    }
    pub fn iwram(&self) -> &[u8] {
        &self.iwram
    }
    pub fn ewram(&self) -> &[u8] {
        &self.ewram
    }

    pub fn set_waits(&mut self) {
        let w = self.waitcnt as u32;
        const N: [u32; 4] = [5, 4, 3, 9];
        for (i, slow) in [(0, 3), (1, 5), (2, 9)] {
            let (n, s) = if self.fast_rom { (2, 1) } else { (N[(w >> (2 + i * 3) & 3) as usize], if w >> (4 + i * 3) & 1 != 0 { 2 } else { slow }) };
            self.waits[i] = [n, s];
        }
        self.waits[3] = [N[w as usize & 3]; 2];
    }
    fn wait(&self, a: u32, burst: bool) -> u32 {
        self.waits[(a >> 25 & 3) as usize][burst as usize]
    }

    fn raise(&mut self, flag: u16) {
        self.flags[1] |= flag;
        self.settle = 3;
    }
    fn step_irq(&mut self) {
        self.sync = self.master[0] && self.enable[0] & self.flags[0] != 0;
        self.enable[0] = self.enable[1];
        self.flags[0] = self.flags[1];
        self.master[0] = self.master[1];
        self.settle -= 1;
    }
    pub fn wanted(&self) -> bool {
        self.enable[0] & self.flags[0] != 0
    }
    /// Cycles que l'on peut passer d'un coup quand le processeur dort.
    pub fn quiet(&self) -> u32 {
        if self.settle > 0 || self.dma_any || self.timers_busy { 1 } else { self.next.saturating_sub(self.now).clamp(1, LINE) as u32 }
    }

    #[inline(always)]
    pub fn step(&mut self, n: u32) {
        let end = self.now + n as u64;
        if end <= self.next && (self.settle == 0 || self.stalling) && !self.timers_busy {
            self.now = end;
        } else {
            self.crawl(end);
        }
    }
    #[inline(never)]
    fn crawl(&mut self, end: u64) {
        while self.now < end {
            let busy = self.settle > 0 && !self.stalling || self.timers_busy;
            if !busy && self.now < self.next {
                self.now = end.min(self.next);
                continue;
            }
            if self.settle > 0 && !self.stalling {
                self.step_irq();
            }
            for i in 0..4 {
                if self.timers[i].due == self.now {
                    self.overflow(i);
                }
            }
            if self.timers_busy {
                self.latch_timers();
            }
            if self.line_at + self.phase_at() as u64 == self.now {
                self.event();
            }
            self.now += 1;
            self.plan();
        }
    }
    fn plan(&mut self) {
        self.next = self.timers.iter().fold(self.line_at + self.phase_at() as u64, |n, t| n.min(t.due));
    }
    fn phase_at(&self) -> u32 {
        // Le dessin peut être retardé pour certains jeux.
        [0, 1, 2, 5, self.draw_at, 1007, 1008, 1009, 1231][self.phase]
    }

    fn event(&mut self) {
        let line = self.vcount;
        match self.phase {
            0 => {
                self.keypad();
                self.status = self.status & !1 | (160..227).contains(&line) as u16;
                self.ppu.start_line(line, self.stopped);
                self.frame_done |= line == 160;
                if self.serial[8] & 0x80 != 0 && (self.serial[8] & 1 != 0 || self.serial[9] >> 4 & 3 == 2) {
                    // Personne au bout du câble : tout se lit à un.
                    self.serial[8] &= !0x80;
                    let (n, irq) = (if self.serial[9] >> 4 & 3 == 2 { 2..8 } else { 0..4 }, self.serial[9] & 0x40 != 0);
                    self.serial[n].fill(0xFF);
                    if irq {
                        self.raise(SERIAL);
                    }
                }
            }
            1 => {
                let same = line == self.vcompare as u32;
                self.status = self.status & !4 | (same as u16) << 2;
                if line == 160 && self.status & 8 != 0 {
                    self.raise(VBLANK);
                }
            }
            2 => {
                if self.status & 0x24 == 0x24 {
                    self.raise(VCOUNT);
                }
                if line == 160 {
                    self.start_dma(1);
                }
            }
            3 => {
                if line == 162 {
                    let c = &mut self.dma[3];
                    if self.capture {
                        c.control &= 0x7FFF;
                    }
                    self.capture = !self.capture && c.timing() == 3 && c.enabled();
                }
                if (2..162).contains(&line) && self.capture && self.dma[3].enabled() && self.dma[3].timing() == 3 {
                    self.dma[3].active = true;
                    self.dma_any = true;
                }
            }
            4 => self.ppu.draw_line(line),
            5 => self.status |= 2,
            6 => {
                if self.status & 0x10 != 0 {
                    self.raise(HBLANK);
                }
            }
            7 => {
                if line < 160 {
                    self.start_dma(2);
                }
            }
            _ => {
                self.status &= !2;
                self.vcount = (line + 1) % LINES;
                self.line_at += LINE;
                self.phase = STEPS - 1;
            }
        }
        self.phase = (self.phase + 1) % STEPS;
    }

    fn keypad(&mut self) {
        let mask = self.keycnt & 0x3FF;
        let down = self.keys & mask;
        self.key_met = if self.keycnt & 0x8000 != 0 { down == mask } else { down != 0 };
        let irq = self.key_met && self.keycnt & 0x4000 != 0;
        if irq && !self.key_irq {
            self.raise(KEYPAD);
        }
        self.key_irq = irq;
    }
    pub fn set_keys(&mut self, keys: u16) {
        if keys != self.keys {
            // La ligne retombe un instant quand une touche change.
            self.key_irq = false;
        }
        self.keys = keys;
    }

    // Minuteries.

    fn overflow(&mut self, i: usize) {
        let t = &mut self.timers[i];
        (t.count, t.since) = (t.reload, self.now + 1);
        t.plan();
        if t.irq {
            self.raise(TIMER << i);
        }
        for n in 0..2 {
            if self.apu.fifo_timer(n) == i {
                self.feed(n);
            }
        }
        if let Some(t) = self.timers.get_mut(i + 1)
            && t.enable && t.cascade
        {
            t.count = t.count.wrapping_add(1);
            if t.count == 0 {
                self.overflow(i + 1);
            }
        }
    }
    fn latch_timers(&mut self) {
        let t1 = self.now + 1;
        let mut busy = false;
        for (i, t) in self.timers.iter_mut().enumerate() {
            if std::mem::take(&mut t.pending) {
                (t.count, t.since) = (t.reload, t1);
                t.plan();
            }
            for k in 0..2 {
                if std::mem::take(&mut t.new_reload[k].0) {
                    let shift = k * 8;
                    t.reload = t.reload & !(0xFF << shift) | (t.new_reload[k].1 as u16) << shift;
                }
            }
            if std::mem::take(&mut t.new_control.0) {
                let (c, was) = (t.new_control.1, t.enable);
                t.settle(t1);
                t.shift = [0, 6, 8, 10][c as usize & 3];
                (t.irq, t.enable, t.cascade) = (c & 0x40 != 0, c & 0x80 != 0, i > 0 && c & 4 != 0);
                t.pending = !was && t.enable;
                busy |= t.pending;
                t.plan();
            }
        }
        self.timers_busy = busy;
    }
    fn feed(&mut self, n: usize) {
        self.apu.run(self.now);
        if self.apu.fifo_next(n, self.now) > 3 {
            return;
        }
        let c = &mut self.dma[1 + n];
        if c.enabled() && c.timing() == 3 {
            c.active = true;
            c.ready_at = self.now + 3;
            // Toujours quatre mots, vers la même adresse.
            c.control = c.control & !0x60 | 0x440;
            c.now_length = 4;
            self.dma_any = true;
        }
    }

    // Transferts.

    fn start_dma(&mut self, timing: u16) {
        for c in &mut self.dma {
            if c.enabled() && c.timing() == timing {
                c.active = true;
                self.dma_any = true;
            }
        }
    }
    /// Vrai si un transfert vient de prendre le bus : la rafale du processeur est rompue.
    #[inline(always)]
    pub fn run_dma(&mut self) -> bool {
        if !self.dma_any || self.stalling {
            return false;
        }
        self.stalling = true;
        let ran = self.dma_step();
        while ran && self.dma_step() {}
        self.stalling = false;
        ran
    }
    fn dma_step(&mut self) -> bool {
        let ready = self.dma.iter().position(|c| c.active && self.now >= c.ready_at);
        if !self.dma_active {
            if self.locked || ready.is_none() {
                return false;
            }
            self.dma_active = true;
            self.prefetch_step(1);
            return true;
        }
        if self.dma_write {
            self.dma_store(self.dma_channel as usize);
            return true;
        }
        if let Some(i) = ready {
            self.dma_load(i);
            return true;
        }
        self.prefetch_step(1);
        (self.dma_burst, self.dma_channel, self.dma_active) = (false, 0, false);
        self.dma_any = self.dma.iter().any(|c| c.active);
        false
    }
    fn dma_load(&mut self, i: usize) {
        if self.dma_channel != i as u8 {
            (self.dma_burst, self.dma_channel) = (false, i as u8);
        }
        let c = self.dma[i];
        let word = c.control & 0x400 != 0;
        let (mode, size) = if word { (WORD, 4) } else { (HALF, 2) };
        let a = c.now_source & SOURCE[i];
        if a < 0x0200_0000 {
            self.prefetch_step(1);
        } else {
            let mut v = self.load(mode, a & !(size - 1), self.dma_burst);
            self.dma_burst |= matches!(a >> 24, 8..=13);
            if !word {
                v = (v & 0xFFFF) * 0x1_0001;
            }
            self.dma[i].data = v;
        }
        let c = &mut self.dma[i];
        match c.control >> 7 & 3 {
            0 => c.now_source = c.now_source.wrapping_add(size),
            1 => c.now_source = c.now_source.wrapping_sub(size),
            _ => {}
        }
        self.dma_write = true;
    }
    fn dma_store(&mut self, i: usize) {
        let c = self.dma[i];
        let word = c.control & 0x400 != 0;
        let (mode, size) = if word { (WORD, 4) } else { (HALF, 2) };
        let a = c.now_target & TARGET[i];
        if a < 0x0200_0000 {
            self.prefetch_step(1);
        } else {
            let a = a & !(size - 1);
            let v = if word { c.data } else { c.data >> ((a & 2) * 8) };
            self.store(mode, a, v, self.dma_burst);
            self.dma_burst |= matches!(a >> 24, 8..=13);
        }
        let c = &mut self.dma[i];
        match c.control >> 5 & 3 {
            0 | 3 => c.now_target = c.now_target.wrapping_add(size),
            1 => c.now_target = c.now_target.wrapping_sub(size),
            _ => {}
        }
        c.now_length = c.now_length.wrapping_sub(1);
        self.dma_write = false;
        if c.now_length & LENGTH[i] == 0 {
            c.active = false;
            if c.control >> 5 & 3 == 3 {
                c.now_target = c.target;
            }
            if c.control & 0x200 == 0 || c.timing() == 0 {
                c.control &= 0x7FFF;
            } else {
                c.now_length = c.length;
            }
            let c = self.dma[i];
            if c.control & 0x4000 != 0 {
                self.raise(DMA << i);
            }
            if c.control & 0x800 != 0 && i == 3 {
                self.raise(GAMEPAK);
            }
        }
    }
    fn write_dma(&mut self, a: u32, v: u8) {
        let (i, r) = (((a - 0xB0) / 12) as usize, (a - 0xB0) % 12);
        let c = &mut self.dma[i];
        let put = |old: u32, n: u32| old & !(0xFF << (n * 8)) | (v as u32) << (n * 8);
        match r {
            0..=3 => c.source = put(c.source, r),
            4..=7 => c.target = put(c.target, r - 4),
            8 | 9 => c.length = put(c.length, r - 8),
            10 => c.control = c.control & 0xFF00 | v as u16 & 0xE0,
            _ => {
                let was = c.enabled();
                let v = if i == 3 { v } else { v & !8 };
                c.control = c.control & 0xFF | (v as u16) << 8;
                if !was && c.enabled() {
                    (c.now_source, c.now_target, c.now_length) = (c.source, c.target, c.length);
                    if c.timing() == 0 {
                        (c.active, c.ready_at, self.dma_any) = (true, self.now + 2, true);
                    }
                    if i == 3 {
                        let c = *c;
                        self.cart.transfer_hint(c.target, c.length & 0xFFFF);
                    }
                } else if !c.enabled() {
                    c.active = false;
                }
            }
        }
    }

    // Lecture anticipée.

    #[inline(always)]
    fn prefetch_step(&mut self, n: u32) {
        self.step(n);
        if self.waitcnt & 0x4000 != 0 && !self.prefetch.stopped {
            self.prefetch_fill(n);
        }
    }
    fn prefetch_fill(&mut self, mut n: u32) {
        while n > 0 {
            if self.prefetch.load.wrapping_sub(self.prefetch.addr) == 16 {
                (self.prefetch.stopped, self.prefetch.ahead) = (true, false);
                return;
            }
            self.prefetch.ahead = true;
            let k = n.min(self.prefetch.wait.max(1));
            n -= k;
            self.prefetch.wait = self.prefetch.wait.max(1) - k;
            if self.prefetch.wait == 0 {
                if self.prefetch.load & 0x1_FFFE != 0 {
                    self.cart.start((self.prefetch.load & 0x1FF_FFFE) + 2);
                    self.prefetch.load += 2;
                }
                self.prefetch.wait = self.wait(self.prefetch.load, true);
            }
        }
    }
    fn prefetch_sync(&mut self, size: u32, a: u32) {
        if self.prefetch.wait == 1 {
            self.step(1);
        }
        self.prefetch = Prefetch { addr: a + size, load: a + size, wait: self.wait(a + size, true), stopped: false, ahead: false };
    }
    fn prefetch_reset(&mut self) {
        if self.prefetch.wait == 1 {
            self.step(1);
        }
        self.prefetch = Prefetch { stopped: true, ..Prefetch::default() };
    }
    fn prefetch_read(&mut self) -> u32 {
        if self.prefetch.addr == self.prefetch.load {
            if self.prefetch.stopped {
                self.prefetch.stopped = false;
                self.prefetch.wait = self.wait(self.prefetch.load, false);
            }
            // Un tour de plus peut être nécessaire au bord d'une page.
            for _ in 0..2 {
                if self.prefetch.addr == self.prefetch.load {
                    self.prefetch_step(self.prefetch.wait);
                }
            }
        }
        let v = self.cart.peek(self.prefetch.addr);
        let v = self.cheats.word(self.prefetch.addr & 0x1FF_FFFF | 0x800_0000, v, false) as u32;
        self.prefetch.addr += 2;
        v
    }

    // Bus.

    fn rom_half(&mut self, a: u32, burst: &mut bool) -> u32 {
        if !*burst {
            self.cart.start(a);
        }
        self.step(self.wait(a, *burst));
        *burst = true;
        let v = self.cart.read(a);
        self.cheats.word(a & 0x1FF_FFFF | 0x800_0000, v, false) as u32
    }

    #[inline(always)]
    fn load(&mut self, mode: u8, a: u32, burst: bool) -> u32 {
        let (word, half) = (mode & WORD != 0, mode & HALF != 0);
        let v = match a >> 24 {
            3 => {
                self.prefetch_step(1);
                let i = a as usize & 0x7FFC;
                let v = u32::from_le_bytes(self.iwram[i..i + 4].try_into().unwrap());
                // Le bus de cette mémoire garde les octets non lus du dernier accès.
                let mask = if word { !0 } else if half { 0xFFFF << ((a & 2) * 8) } else { 0xFF << ((a & 3) * 8) };
                self.iwram_bus = self.iwram_bus & !mask | v & mask;
                self.iwram_bus
            }
            2 => {
                self.prefetch_step(if word { self.ewram_wait * 2 } else { self.ewram_wait });
                let i = a as usize & 0x3_FFFC;
                let v = u32::from_le_bytes(self.ewram[i..i + 4].try_into().unwrap());
                if word { v } else { (v >> ((a & 2) * 8) & 0xFFFF) * 0x1_0001 }
            }
            8..=13 => {
                let mut burst = burst && self.cart.burst;
                if mode & FETCH != 0 {
                    if a & 0x1_FFFE != 0 && self.waitcnt & 0x4000 != 0 && a == self.prefetch.addr && (self.prefetch.addr != self.prefetch.load || self.prefetch.ahead) {
                        self.prefetch_step(1);
                        let v = self.prefetch_read();
                        let v = if word { v | self.prefetch_read() << 16 } else { v * 0x1_0001 };
                        self.mdr = v;
                        return if word { v } else { v >> ((a & 2) * 8) };
                    }
                    let a = if word { a & !3 } else { a & !1 };
                    self.prefetch_sync(if word { 4 } else { 2 }, a);
                } else {
                    self.prefetch_reset();
                }
                if word {
                    self.rom_half(a & !3, &mut burst) | self.rom_half(a & !3 | 2, &mut burst) << 16
                } else {
                    self.rom_half(a, &mut burst) * 0x1_0001
                }
            }
            0 | 1 => {
                self.prefetch_step(1);
                if a < 0x4000 {
                    // Lisible seulement par lui-même.
                    if self.fetch_at < 0x4000 {
                        let i = a as usize & 0x3FFC;
                        self.bios_bus = u32::from_le_bytes(self.bios[i..i + 4].try_into().unwrap());
                    }
                    self.bios_bus
                } else {
                    self.mdr
                }
            }
            4 => {
                self.prefetch_step(1);
                self.load_io(mode, a)
            }
            5 | 6 => {
                let mut f = |a: u32| {
                    self.video_wait(a);
                    if a >> 24 == 5 { self.ppu.pram[a as usize >> 1 & 511] as u32 } else { self.ppu.read_vram(a) as u32 }
                };
                if word { f(a & !3) | f(a | 2) << 16 } else { f(a) * 0x1_0001 }
            }
            7 => {
                self.prefetch_step(1);
                let i = a as usize >> 1 & 510;
                self.ppu.oam[i] as u32 | (self.ppu.oam[i + 1] as u32) << 16
            }
            14 | 15 => {
                self.prefetch_reset();
                self.step(self.wait(a, false));
                self.cart.read_backup(a) as u32 * 0x101_0101
            }
            _ => {
                self.prefetch_step(1);
                self.mdr
            }
        };
        self.mdr = v;
        if word { v } else if half { v >> ((a & 2) * 8) } else { v >> ((a & 3) * 8) }
    }

    /// L'image passe avant le processeur pour lire les palettes.
    fn video_wait(&mut self, a: u32) {
        self.prefetch_step(1);
        if a >> 24 == 5 && self.vcount < 160 && self.ppu.busy() {
            while matches!(self.now - self.line_at, 46..=1005) && (self.now - self.line_at) & 3 == 2 {
                self.prefetch_step(1);
            }
        }
    }

    #[inline(always)]
    fn store(&mut self, mode: u8, a: u32, v: u32, burst: bool) {
        let (word, half) = (mode & WORD != 0, mode & HALF != 0);
        self.mdr = v;
        match a >> 24 {
            3 => {
                self.prefetch_step(1);
                let i = a as usize & 0x7FFF;
                if word {
                    self.iwram_bus = v;
                    self.iwram[i & !3..][..4].copy_from_slice(&v.to_le_bytes());
                } else if half {
                    let s = (a & 2) * 8;
                    self.iwram_bus = self.iwram_bus & !(0xFFFF << s) | (v & 0xFFFF) << s;
                    self.iwram[i & !1..][..2].copy_from_slice(&(v as u16).to_le_bytes());
                } else {
                    let s = (a & 3) * 8;
                    self.iwram_bus = self.iwram_bus & !(0xFF << s) | (v & 0xFF) << s;
                    self.iwram[i] = v as u8;
                }
            }
            2 => {
                self.prefetch_step(if word { self.ewram_wait * 2 } else { self.ewram_wait });
                let i = a as usize & 0x3_FFFF;
                if word {
                    self.ewram[i & !3..][..4].copy_from_slice(&v.to_le_bytes());
                } else if half {
                    self.ewram[i & !1..][..2].copy_from_slice(&(v as u16).to_le_bytes());
                } else {
                    self.ewram[i] = v as u8;
                }
            }
            4 => {
                self.prefetch_step(1);
                self.store_io(mode, a, v);
            }
            5 => {
                let mut f = |a: u32, v: u32| {
                    self.video_wait(a);
                    self.ppu.pram[a as usize >> 1 & 511] = if mode & BYTE != 0 { (v as u16 & 0xFF) * 0x101 } else { v as u16 };
                };
                f(if word { a & !3 } else { a }, v);
                if word {
                    f(a | 2, v >> 16);
                }
                self.touch_video(true);
            }
            6 => {
                self.prefetch_step(1);
                if word {
                    self.ppu.write_vram(a & !3, v as u16);
                    self.prefetch_step(1);
                    self.ppu.write_vram(a | 2, (v >> 16) as u16);
                } else if half {
                    self.ppu.write_vram(a, v as u16);
                } else {
                    self.ppu.write_vram_byte(a, v as u8);
                }
            }
            7 => {
                self.prefetch_step(1);
                let i = a as usize >> 1 & 511;
                if word {
                    (self.ppu.oam[i & !1], self.ppu.oam[i | 1]) = (v as u16, (v >> 16) as u16);
                } else if half {
                    self.ppu.oam[i] = v as u16;
                }
            }
            8..=13 => {
                let mut burst = burst && self.cart.burst;
                self.prefetch_reset();
                for (a, v) in if word { [Some((a & !3, v as u16)), Some((a | 2, (v >> 16) as u16))] } else { [Some((a, v as u16)), None] }.into_iter().flatten() {
                    if !burst {
                        self.cart.start(a);
                    }
                    self.step(self.wait(a, burst));
                    self.cart.write(a, v);
                    burst = true;
                }
            }
            14 | 15 => {
                self.prefetch_reset();
                self.step(self.wait(a, false));
                let s = if word { (a & 3) * 8 } else if half { (a & 1) * 8 } else { 0 };
                self.cart.write_backup(a, (v >> s) as u8);
            }
            _ => self.prefetch_step(1),
        }
    }

    /// Un réglage de l'image a changé : si la ligne est en cours, sa fin est redessinée.
    fn touch_video(&mut self, colors_only: bool) {
        let at = self.now - self.line_at;
        if self.vcount < 160 && self.phase > 4 && at < 1006 {
            self.ppu.redraw(self.vcount, (at.saturating_sub(46) / 4) as usize, colors_only);
        }
    }

    // Registres.

    fn load_io(&mut self, mode: u8, a: u32) -> u32 {
        let r = a & 0xFF_FFFF;
        if r >= 0x400 && r & 0xFFFC != 0x800 {
            return self.mdr;
        }
        let r = if r >= 0x400 { 0x800 | r & 3 } else { r };
        if matches!(r, 0x60..=0x9F) {
            self.apu.run(self.now);
        }
        if mode & WORD != 0 {
            let r = r & !3;
            (0..4).fold(0, |v, i| v | (self.read_io(r + i) as u32) << (i * 8))
        } else if mode & HALF != 0 {
            let r = r & !1;
            (self.read_io(r) as u32 | (self.read_io(r + 1) as u32) << 8) * 0x1_0001
        } else {
            self.read_io(r) as u32 * 0x101_0101
        }
    }
    fn store_io(&mut self, mode: u8, a: u32, v: u32) {
        let r = a & 0xFF_FFFF;
        if r >= 0x400 && r & 0xFFFC != 0x800 {
            return;
        }
        let r = if r >= 0x400 { 0x800 | r & 3 } else { r };
        if matches!(r, 0x60..=0xA7) {
            self.apu.run(self.now);
        }
        let (r, n) = if mode & WORD != 0 { (r & !3, 4) } else if mode & HALF != 0 { (r & !1, 2) } else { (r, 1) };
        for i in 0..n {
            self.write_io(r + i, (v >> (i * 8)) as u8);
        }
        if r < 0x58 {
            self.touch_video(false);
        }
    }

    fn read_io(&self, a: u32) -> u8 {
        let byte = |v: u16| if a & 1 == 0 { v as u8 } else { (v >> 8) as u8 };
        match a {
            4 => self.status as u8,
            5 => self.vcompare,
            6 => self.vcount as u8,
            7 => 0,
            0..=0x57 => self.ppu.read(a).unwrap_or((self.mdr >> ((a & 3) * 8)) as u8),
            0x60..=0x9F => self.apu.read(a).unwrap_or((self.mdr >> ((a & 3) * 8)) as u8),
            0xB0..=0xDF if (a - 0xB0) % 12 >= 8 => {
                let c = &self.dma[((a - 0xB0) / 12) as usize];
                if (a - 0xB0) % 12 < 10 { 0 } else { byte(c.control) }
            }
            0x100..=0x10F => {
                let t = &self.timers[(a >> 2 & 3) as usize];
                match a & 3 {
                    0 | 1 => byte(t.at(self.now)),
                    2 => {
                        let f = match t.shift { 0 => 0, 6 => 1, 8 => 2, _ => 3 };
                        f | (t.cascade as u8) << 2 | (t.irq as u8) << 6 | (t.enable as u8) << 7
                    }
                    _ => 0,
                }
            }
            0x130 | 0x131 => byte(!self.keys & 0x3FF),
            0x132 | 0x133 => byte(self.keycnt),
            0x120..=0x12B | 0x134..=0x137 | 0x140..=0x143 | 0x150..=0x15B => self.serial[(a - 0x120) as usize],
            0x200 | 0x201 => byte(self.enable[0]),
            0x202 | 0x203 => byte(self.flags[0]),
            0x204 | 0x205 => byte(self.waitcnt),
            0x208 => self.master[0] as u8,
            0x300 => self.booted as u8,
            0x206 | 0x207 | 0x209..=0x20B | 0x301..=0x303 => 0,
            0x800..=0x803 => self.memcnt[a as usize & 3],
            _ => (self.mdr >> ((a & 3) * 8)) as u8,
        }
    }

    fn write_io(&mut self, a: u32, v: u8) {
        let put = |old: u16| if a & 1 == 0 { old & 0xFF00 | v as u16 } else { old & 0xFF | (v as u16) << 8 };
        match a {
            4 => self.status = self.status & 7 | v as u16 & 0x38,
            5 => self.vcompare = v,
            0..=0x57 => self.ppu.write(a, v),
            0x60..=0xA7 => self.apu.write(a, v),
            0xB0..=0xDF => self.write_dma(a, v),
            0x100..=0x10F => {
                let t = &mut self.timers[(a >> 2 & 3) as usize];
                match a & 3 {
                    k @ (0 | 1) => t.new_reload[k as usize] = Option8(true, v),
                    2 => t.new_control = Option8(true, v),
                    _ => return,
                }
                self.timers_busy = true;
            }
            0x120..=0x12B | 0x134..=0x15B => self.serial[(a - 0x120) as usize] = v,
            0x132 | 0x133 => self.keycnt = put(self.keycnt) & 0xC3FF,
            0x200 | 0x201 => {
                self.enable[1] = put(self.enable[1]);
                self.settle = 3;
            }
            0x202 | 0x203 => {
                self.flags[1] &= !put(0);
                self.settle = 3;
            }
            0x204 | 0x205 => {
                self.waitcnt = put(self.waitcnt) & 0x5FFF;
                self.set_waits();
            }
            0x208 => {
                self.master[1] = v & 1 != 0;
                self.settle = 3;
            }
            0x300 => self.booted |= v & 1 != 0,
            0x301 if self.fetch_at < 0x4000 => {
                if v & 0x80 == 0 { self.halted = true } else { self.stopped = true }
            }
            0x800..=0x803 => {
                self.memcnt[a as usize & 3] = v;
                // Quinze bloquerait la vraie console.
                self.ewram_wait = 16 - (self.memcnt[3] as u32 & 15);
            }
            _ => {}
        }
    }
}

impl Bus for Hw {
    #[inline(always)]
    fn get(&mut self, mode: u8, a: u32, burst: bool) -> u32 {
        let cut = self.run_dma();
        let burst = burst && !cut;
        self.line = self.sync;
        if mode & FETCH != 0 {
            self.fetch_at = a;
        }
        let v = self.load(mode, a, burst);
        if !matches!(a >> 24, 8..=13) {
            self.cart.burst = false;
        }
        v
    }
    #[inline(always)]
    fn set(&mut self, mode: u8, a: u32, v: u32, burst: bool) {
        let cut = self.run_dma();
        let burst = burst && !cut;
        self.line = self.sync;
        self.store(mode, a, v, burst);
        if !matches!(a >> 24, 8..=13) {
            self.cart.burst = false;
        }
    }
    #[inline(always)]
    fn idle(&mut self) {
        if !self.dma_any || !self.dma_step() {
            self.line = self.sync;
            self.prefetch_step(1);
        }
    }
    fn irq(&self) -> bool {
        self.line
    }
    fn lock(&mut self, on: bool) {
        if on {
            self.run_dma();
        }
        self.locked = on;
    }
}
