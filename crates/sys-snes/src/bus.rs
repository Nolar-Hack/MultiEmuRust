//! Ce qui entoure le processeur principal : horloge, interruptions, copies DMA et registres.

use crate::{apu::Apu, cart::{self, Cart}, pad::Port, ppu::Ppu};
use cpu_65816::Bus;
use emu_core::persist;

#[derive(Clone, Copy)]
struct Channel {
    dma: bool,
    hdma: bool,
    control: u8,
    target: u8,
    source: u16,
    source_bank: u8,
    /// Taille du DMA, ou adresse indirecte du HDMA.
    size: u16,
    indirect_bank: u8,
    table: u16,
    lines: u8,
    unknown: u8,
    completed: bool,
    transfer: bool,
}
persist!(Channel { dma, hdma, control, target, source, source_bank, size, indirect_bank, table, lines, unknown, completed, transfer });
impl Channel {
    fn active(&self) -> bool {
        self.hdma && !self.completed
    }
}

pub struct Hw {
    /// Codes de triche en service.
    pub cheats: emu_core::cheat::Cheats,
    pub ppu: Ppu,
    pub apu: Apu,
    pub cart: Cart,
    pub wram: Vec<u8>,
    pub ports: [Port; 2],
    pub open: u8,
    /// Point visé par le pistolet, dans l'image.
    pub aim: Option<[u32; 2]>,

    // Position du faisceau et prochain moment où il peut se passer quelque chose.
    h: u32,
    v: u32,
    period: u32,
    lines: u32,
    field: bool,
    interlace: bool,
    next: u32,
    clock: u32,
    /// Instants jusqu'auxquels le son et la cartouche ont tourné.
    done: [u32; 2],
    pub frame_done: bool,

    irq_lock: bool,
    refresh_at: u32,
    refreshed: bool,
    setup_at: u32,
    setup_done: bool,
    hdma_done: bool,

    nmi_valid: bool,
    nmi_line: bool,
    nmi_edge: bool,
    pub nmi: bool,
    nmi_hold: bool,
    irq_valid: bool,
    irq_line: bool,
    irq_edge: bool,
    pub irq: bool,
    irq_hold: bool,
    pub pending: bool,
    wake: bool,

    cycle: u32,
    dma_clock: u32,
    dma_active: bool,
    dma_pending: bool,
    hdma_pending: bool,
    hdma_run: bool,
    copying: bool,

    joy_step: u8,
    joy_bits: [u8; 2],
    cpu_latch: bool,
    joy_latch: bool,

    wram_at: u32,
    irq_mode: u8,
    nmi_on: bool,
    joy_on: bool,
    pio: u8,
    mul: [u8; 2],
    div: u16,
    htime: u32,
    vtime: u32,
    speed: u32,
    rddiv: u16,
    rdmpy: u16,
    joy: [u16; 4],
    mul_left: u8,
    div_left: u8,
    shift: u32,
    channels: [Channel; 8],
}
persist!(Hw { ppu, apu, cart, wram, ports, open, h, v, period, lines, field, interlace, next, clock, done, irq_lock, refresh_at, refreshed,
    setup_at, setup_done, hdma_done, nmi_valid, nmi_line, nmi_edge, nmi, nmi_hold, irq_valid, irq_line, irq_edge, irq, irq_hold, pending,
    wake, cycle, dma_clock, dma_active, dma_pending, hdma_pending, hdma_run, copying, joy_step, joy_bits, cpu_latch, joy_latch, wram_at,
    irq_mode, nmi_on, joy_on, pio, mul, div, htime, vtime, speed, rddiv, rdmpy, joy, mul_left, div_left, shift, channels });

const HDMA_AT: u32 = 1104;

impl Hw {
    pub fn new(cart: Cart, pal: bool, clock: f64) -> Self {
        let channel = Channel {
            dma: false, hdma: false, control: 0xFF, target: 0xFF, source: 0xFFFF, source_bank: 0xFF, size: 0xFFFF, indirect_bank: 0xFF,
            table: 0xFFFF, lines: 0xFF, unknown: 0xFF, completed: false, transfer: false,
        };
        Self {
            cheats: Default::default(),
            ppu: Ppu::new(pal), apu: Apu::new(clock), cart, wram: vec![0x55; 0x20000], ports: Default::default(), open: 0, aim: None,
            h: 0, v: 0, period: 1364, lines: if pal { 312 } else { 262 }, field: false, interlace: false, next: 0, clock: 0, done: [0; 2],
            frame_done: false, irq_lock: false, refresh_at: 538, refreshed: false, setup_at: 12, setup_done: false, hdma_done: false,
            nmi_valid: false, nmi_line: false, nmi_edge: false, nmi: false, nmi_hold: false, irq_valid: false, irq_line: false,
            irq_edge: false, irq: false, irq_hold: false, pending: false, wake: false, cycle: 6, dma_clock: 0,
            dma_active: false, dma_pending: false, hdma_pending: false, hdma_run: false, copying: false, joy_step: 33, joy_bits: [0; 2],
            cpu_latch: false, joy_latch: false, wram_at: 0, irq_mode: 0, nmi_on: false, joy_on: false, pio: 0xFF, mul: [0xFF; 2],
            div: 0xFFFF, htime: 0x200 << 2, vtime: 0x1FF, speed: 8, rddiv: 0, rdmpy: 0, joy: [0; 4], mul_left: 0, div_left: 0, shift: 0,
            channels: [channel; 8],
        }
    }

    pub fn restart(&mut self, clock: f64) {
        let mut cart = Cart::empty();
        std::mem::swap(&mut cart, &mut self.cart);
        cart.reset();
        let ports = std::mem::take(&mut self.ports);
        let wram = std::mem::take(&mut self.wram);
        let cheats = std::mem::take(&mut self.cheats);
        *self = Self { ports, wram, cheats, aim: self.aim, ..Self::new(cart, self.ppu.pal, clock) };
    }

    /// Fait avancer la console de `clocks` cycles de l'horloge principale.
    pub fn step(&mut self, clocks: u32) {
        self.irq_lock = false;
        if self.h + clocks < self.next {
            self.h += clocks;
            self.clock = self.clock.wrapping_add(clocks);
            // Une demande que le jeu n'a pas encore acquittée se répète tous les quatre cycles.
            if self.irq_line && self.irq_mode != 0 && (clocks >= 4 || self.h & 2 != 0) {
                self.irq_edge = true;
            }
        } else {
            self.careful(clocks);
        }
        if self.clock.wrapping_sub(self.done[1]) >= self.cart.patience {
            self.sync_cart();
        }
    }
    fn careful(&mut self, clocks: u32) {
        for _ in 0..clocks / 2 {
            self.clock = self.clock.wrapping_add(2);
            self.h += 2;
            if self.h >= self.period {
                self.new_line();
            }
            if self.h & 2 != 0 {
                self.poll_nmi();
                self.poll_irq();
            }
            if self.clock & 127 == 0 {
                self.joypad();
            }
        }
        if !self.refreshed && self.h >= self.refresh_at {
            // La mémoire dynamique se rafraîchit : le processeur attend 40 cycles.
            self.refreshed = true;
            for _ in 0..5 {
                self.step(8);
                self.arithmetic();
            }
        }
        if !self.setup_done && self.h >= self.setup_at {
            self.setup_done = true;
            for c in &mut self.channels {
                (c.completed, c.transfer) = (false, false);
            }
            if self.channels.iter().any(|c| c.hdma) {
                (self.hdma_pending, self.hdma_run) = (true, false);
            }
        }
        if !self.hdma_done && self.h >= HDMA_AT {
            self.hdma_done = true;
            if self.channels.iter().any(Channel::active) {
                (self.hdma_pending, self.hdma_run) = (true, true);
            }
        }
        self.schedule();
    }
    /// Jusqu'où l'on peut avancer sans que rien ne change.
    fn schedule(&mut self) {
        let hirq = self.irq_mode & 1 != 0;
        if self.h < 16 || self.irq_hold || self.nmi_hold || hirq && self.irq_valid {
            self.next = 0;
            return;
        }
        let mut n = self.period;
        if !self.refreshed { n = n.min(self.refresh_at) }
        if !self.setup_done { n = n.min(self.setup_at) }
        if !self.hdma_done { n = n.min(HDMA_AT) }
        if hirq && self.h <= self.htime + 10 { n = n.min((self.htime + 4).max(self.h)) }
        if self.joy_step < 33 || self.v == self.ppu.bottom() && self.h <= 400 {
            n = n.min(self.h + 128 - (self.clock & 127));
        }
        self.next = n;
    }

    fn new_line(&mut self) {
        self.h -= self.period;
        self.ppu.end_line();
        self.v += 1;
        if self.v == 128 {
            self.interlace = self.ppu.interlace;
            self.lines += (self.interlace && !self.field) as u32;
        }
        if self.v == self.lines {
            self.lines = if self.ppu.pal { 312 } else { 262 };
            self.v = 0;
            self.field = !self.field;
            self.ppu.field = self.field;
            self.ppu.frame_start();
        }
        self.period = 1364;
        if !self.ppu.pal && !self.interlace && self.field && self.v == 240 { self.period -= 4 }
        if self.ppu.pal && self.interlace && self.field && self.v == 311 { self.period += 4 }
        self.ppu.v = self.v;

        self.sync_sound();
        self.sync_cart();
        if let Some([x, y]) = self.aim && y + 1 == self.v && self.pio & 0x80 != 0 {
            // Le faisceau passe sous le pistolet.
            self.ppu.latch(x + 24, self.v);
        }
        if self.v == 0 {
            self.setup_at = 12 + (self.clock & 7);
            self.setup_done = false;
            self.joy_step = 33;
        }
        self.refresh_at = 538 - (self.clock & 7);
        self.refreshed = false;
        let bottom = self.ppu.bottom();
        if self.v < bottom {
            self.hdma_done = false;
        }
        if self.v == bottom {
            self.ppu.vblank();
            self.frame_done = true;
        }
    }

    pub fn sync_cart(&mut self) {
        self.cart.run(self.clock.wrapping_sub(self.done[1]));
        self.done[1] = self.clock;
    }
    pub fn sync_sound(&mut self) {
        self.apu.run(self.clock.wrapping_sub(self.done[0]));
        self.done[0] = self.clock;
    }

    fn poll_nmi(&mut self) {
        if std::mem::take(&mut self.nmi_hold) && self.nmi_on {
            self.nmi_edge = true;
        }
        // Le signal arrive deux cycles après le début de la ligne.
        let valid = if self.h >= 2 { self.v >= self.ppu.bottom() } else { self.nmi_valid };
        if valid != self.nmi_valid {
            self.nmi_valid = valid;
            self.nmi_line = valid;
            self.nmi_hold = valid;
        }
    }
    fn poll_irq(&mut self) {
        self.irq_hold = false;
        if self.irq_line && self.irq_mode != 0 {
            self.irq_edge = true;
        }
        let was = self.irq_valid;
        self.irq_valid = self.irq_mode != 0 && {
            let before = |n: u32| if n <= self.h { self.v } else if self.v > 0 { self.v - 1 } else { self.lines - 1 };
            let v = if self.v == 0 && self.h == 6 { 0 } else { before(10) };
            let late = if self.htime == 4 { 6 } else { 10 };
            let h = if self.h >= late { self.h - late } else { self.h + self.period - late };
            (self.irq_mode & 2 == 0 || v == self.vtime) && (self.irq_mode & 1 == 0 || h == self.htime)
        };
        if self.irq_valid && !was {
            (self.irq_line, self.irq_hold) = (true, true);
        }
    }

    /// Un pas de la multiplication ou de la division câblée.
    fn arithmetic(&mut self) {
        if self.mul_left > 0 {
            self.mul_left -= 1;
            if self.rddiv & 1 != 0 {
                self.rdmpy = self.rdmpy.wrapping_add(self.shift as u16);
            }
            self.rddiv >>= 1;
            self.shift <<= 1;
        }
        if self.div_left > 0 {
            self.div_left -= 1;
            self.rddiv <<= 1;
            self.shift >>= 1;
            if self.rdmpy as u32 >= self.shift {
                self.rdmpy = (self.rdmpy as u32 - self.shift) as u16;
                self.rddiv |= 1;
            }
        }
    }

    fn latch_ports(&mut self) {
        let on = self.cpu_latch || self.joy_latch;
        self.ports.iter_mut().for_each(|p| p.latch(on));
    }
    /// Lecture automatique des manettes, un pas tous les 128 cycles.
    fn joypad(&mut self) {
        if self.v == self.ppu.bottom() && self.clock & 255 == 0 && (130..=384).contains(&self.h) {
            self.joy_step = 0;
        } else if self.joy_step >= 33 {
            return;
        } else {
            self.joy_step += 1;
        }
        match self.joy_step {
            0 => {
                self.joy_latch = self.joy_on;
                self.latch_ports();
                if self.joy_on {
                    self.joy = [0; 4];
                }
            }
            1 => {
                self.joy_latch = false;
                self.latch_ports();
            }
            _ => {}
        }
        if self.joy_step != 1 && !self.joy_on {
            self.joy_step = 33;
        } else if self.joy_step >= 2 {
            if self.joy_step & 1 == 0 {
                let select = self.pio;
                self.joy_bits = [self.ports[0].data(select >> 6 & 1 != 0), self.ports[1].data(select >> 7 & 1 != 0)];
            } else {
                for i in 0..4 {
                    self.joy[i] = self.joy[i] << 1 | (self.joy_bits[i & 1] >> (i >> 1) & 1) as u16;
                }
            }
        }
    }

    // Copies directes en mémoire.

    fn dma_requested(&self) -> bool {
        self.channels.iter().any(|c| c.dma)
    }
    fn hdma_requested(&self) -> bool {
        if !self.hdma_pending {
            return false;
        }
        let age = self.h.wrapping_sub(if self.hdma_run { HDMA_AT } else { self.setup_at });
        if self.copying { age >= 16 } else { age != 0 }
    }
    fn dma_edge(&mut self) {
        if !(self.dma_active || self.dma_pending || self.hdma_pending) {
            return;
        }
        if self.dma_active {
            if self.hdma_requested() {
                self.hdma_pending = false;
                if self.channels.iter().any(|c| c.hdma) {
                    let wait = 8 - (self.clock & 7);
                    if !self.dma_requested() {
                        self.dma_clock = wait;
                    }
                    self.step(wait);
                    if self.hdma_run { self.hdma_line() } else { self.hdma_setup() }
                    if !self.dma_requested() {
                        self.step(self.cycle - self.dma_clock % self.cycle);
                        self.dma_active = false;
                    }
                } else if !self.dma_requested() {
                    self.dma_active = false;
                }
            }
            if std::mem::take(&mut self.dma_pending) && self.dma_requested() {
                self.dma_clock = 8 - (self.clock & 7);
                self.step(self.dma_clock);
                self.dma_run();
                self.step(self.cycle - self.dma_clock % self.cycle);
                self.dma_active = false;
            }
        }
        if !self.dma_active && (self.dma_pending || self.hdma_requested()) {
            self.dma_active = true;
        }
    }
    fn dma_step(&mut self, clocks: u32) {
        self.dma_clock += clocks;
        self.step(clocks);
    }
    fn dma_run(&mut self) {
        self.dma_step(8);
        self.dma_edge();
        self.copying = true;
        for i in 0..8 {
            if !self.channels[i].dma {
                continue;
            }
            self.dma_step(8);
            self.dma_edge();
            let mut n = 0;
            loop {
                let c = self.channels[i];
                self.copy(i, (c.source_bank as u32) << 16 | c.source as u32, n);
                n += 1;
                let c = &mut self.channels[i];
                if c.control & 8 == 0 {
                    c.source = if c.control & 16 == 0 { c.source.wrapping_add(1) } else { c.source.wrapping_sub(1) };
                }
                self.dma_edge();
                let c = &mut self.channels[i];
                if !c.dma {
                    break;
                }
                c.size = c.size.wrapping_sub(1);
                if c.size == 0 {
                    c.dma = false;
                    break;
                }
            }
        }
        self.copying = false;
        self.irq_lock = true;
    }
    fn dma_reads(a: u32) -> bool {
        // Le bus principal n'atteint ni les puces vidéo et sonore, ni les registres du processeur.
        !(a & 0x40FF00 == 0x2100 || a & 0x40FE00 == 0x4000 || a & 0x40FFE0 == 0x4200 || a & 0x40FF80 == 0x4300)
    }
    fn read_a(&mut self, a: u32) -> u8 {
        self.dma_step(4);
        self.open = if Self::dma_reads(a) { self.get(a) } else { 0 };
        self.dma_step(4);
        self.open
    }
    fn copy(&mut self, i: usize, a: u32, n: u8) {
        let c = &self.channels[i];
        let step = match c.control & 7 { 1 | 5 => n & 1, 3 | 7 => n >> 1 & 1, 4 => n & 3, _ => 0 };
        let b = 0x2100 | c.target.wrapping_add(step) as u32;
        let valid = b != 0x2180 || a & 0xFE0000 != 0x7E0000 && a & 0x40E000 != 0;
        if c.control & 0x80 == 0 {
            let v = self.read_a(a);
            if valid {
                self.set(b, v);
            }
        } else {
            self.dma_step(4);
            self.open = if valid { self.get(b) } else { 0 };
            self.dma_step(4);
            if Self::dma_reads(a) {
                self.set(a, self.open);
            }
        }
    }
    fn hdma_setup(&mut self) {
        self.dma_step(8);
        for i in 0..8 {
            let c = &mut self.channels[i];
            c.transfer = true;
            if c.hdma {
                (c.dma, c.table, c.lines) = (false, c.source, 0);
                self.hdma_reload(i);
            }
        }
        self.irq_lock = true;
    }
    fn hdma_reload(&mut self, i: usize) {
        let c = self.channels[i];
        let bank = (c.source_bank as u32) << 16;
        let v = self.read_a(bank | c.table as u32);
        if c.lines & 0x7F != 0 {
            return;
        }
        let c = &mut self.channels[i];
        c.lines = v;
        c.table = c.table.wrapping_add(1);
        (c.completed, c.transfer) = (v == 0, v != 0);
        if c.control & 0x40 != 0 {
            let table = c.table;
            c.table = table.wrapping_add(1);
            let low = self.read_a(bank | table as u32);
            self.channels[i].size = (low as u16) << 8;
            if self.channels[i].completed && !self.channels[i + 1..].iter().any(Channel::active) {
                return;
            }
            let c = &mut self.channels[i];
            let table = c.table;
            c.table = table.wrapping_add(1);
            let high = self.read_a(bank | table as u32);
            self.channels[i].size = u16::from_le_bytes([low, high]);
        }
    }
    fn hdma_line(&mut self) {
        self.dma_step(8);
        for i in 0..8 {
            if !self.channels[i].active() {
                continue;
            }
            self.channels[i].dma = false;
            if !self.channels[i].transfer {
                continue;
            }
            for n in 0..[1, 2, 2, 4, 4, 4, 2, 4][self.channels[i].control as usize & 7] {
                let c = &mut self.channels[i];
                let a = if c.control & 0x40 == 0 {
                    c.table = c.table.wrapping_add(1);
                    (c.source_bank as u32) << 16 | c.table.wrapping_sub(1) as u32
                } else {
                    c.size = c.size.wrapping_add(1);
                    (c.indirect_bank as u32) << 16 | c.size.wrapping_sub(1) as u32
                };
                self.copy(i, a, n);
            }
        }
        for i in 0..8 {
            if self.channels[i].active() {
                let c = &mut self.channels[i];
                c.lines = c.lines.wrapping_sub(1);
                c.transfer = c.lines & 0x80 != 0;
                self.hdma_reload(i);
            }
        }
        self.irq_lock = true;
    }

    // Accès sans attente.

    pub fn get(&mut self, a: u32) -> u8 {
        let page = self.cart.pages[(a >> 13) as usize];
        let at = (page & cart::OFFSET) as usize + (a as usize & 0x1FFF);
        match page >> 28 {
            cart::ROM => self.cart.rom[at],
            cart::WRAM => self.wram[at],
            cart::RAM => self.cart.ram[at & self.cart.ram_mask],
            cart::IO => self.get_io(a),
            cart::VECTOR => self.cart.vector(a, at),
            cart::CHIP => {
                self.sync_cart();
                self.cart.chip_read(a, self.open)
            }
            _ => self.open,
        }
    }
    fn set(&mut self, a: u32, v: u8) {
        let page = self.cart.pages[(a >> 13) as usize];
        let at = (page & cart::OFFSET) as usize + (a as usize & 0x1FFF);
        match page >> 28 {
            cart::WRAM => self.wram[at] = v,
            cart::RAM => {
                let m = &mut self.cart.ram[at & self.cart.ram_mask];
                self.cart.dirty |= *m != v;
                *m = v;
            }
            cart::IO => self.set_io(a, v),
            cart::CHIP => {
                self.sync_cart();
                self.cart.chip_write(a, v);
            }
            _ => {}
        }
    }

    fn get_io(&mut self, a: u32) -> u8 {
        let open = self.open;
        match a & 0xFFFF {
            r @ 0x2100..=0x213F => {
                self.ppu.h = self.h;
                self.ppu.read(r as u8, open)
            }
            r @ 0x2140..=0x217F => {
                self.sync_sound();
                self.apu.settle();
                self.apu.port(r as usize & 3)
            }
            0x2180 => {
                let v = self.wram[self.wram_at as usize];
                self.wram_at = self.wram_at + 1 & 0x1FFFF;
                v
            }
            0x4016 => open & 0xFC | self.ports[0].data(self.pio >> 6 & 1 != 0),
            0x4017 => open & 0xE0 | 0x1C | self.ports[1].data(self.pio >> 7 & 1 != 0),
            0x4210 => {
                let v = self.nmi_line;
                if !self.nmi_hold {
                    self.nmi_line = false;
                }
                open & 0x70 | 2 | (v as u8) << 7
            }
            0x4211 => {
                let v = self.irq_line;
                if !self.irq_hold {
                    (self.irq_line, self.irq_edge) = (false, false);
                }
                open & 0x7F | (v as u8) << 7
            }
            0x4212 => {
                let blank = self.h <= 2 || self.h >= 1096;
                open & 0x3E | (self.joy_on && self.joy_step < 33) as u8 | (blank as u8) << 6 | ((self.v >= self.ppu.bottom()) as u8) << 7
            }
            0x4213 => self.pio,
            r @ 0x4214..=0x4217 => (if r < 0x4216 { self.rddiv } else { self.rdmpy }).to_le_bytes()[r as usize & 1],
            r @ 0x4218..=0x421F => self.joy[(r as usize - 0x4218) / 2].to_le_bytes()[r as usize & 1],
            r @ 0x4300..=0x437F => {
                let c = &self.channels[r as usize >> 4 & 7];
                match r & 15 {
                    0 => c.control,
                    1 => c.target,
                    2 => c.source as u8,
                    3 => (c.source >> 8) as u8,
                    4 => c.source_bank,
                    5 => c.size as u8,
                    6 => (c.size >> 8) as u8,
                    7 => c.indirect_bank,
                    8 => c.table as u8,
                    9 => (c.table >> 8) as u8,
                    10 => c.lines,
                    11 | 15 => c.unknown,
                    _ => open,
                }
            }
            0x2000..=0x20FF | 0x2184..=0x3FFF | 0x4400..=0x5FFF => {
                self.sync_cart();
                self.cart.io_read(a, open)
            }
            _ => open,
        }
    }

    fn set_io(&mut self, a: u32, v: u8) {
        match a & 0xFFFF {
            r @ 0x2100..=0x213F => {
                self.ppu.h = self.h;
                self.ppu.write(r as u8, v);
                if r == 0x2133 {
                    self.next = 0;
                }
            }
            r @ 0x2140..=0x217F => {
                self.sync_sound();
                self.apu.send(r as usize & 3, v);
            }
            0x2180 => {
                self.wram[self.wram_at as usize] = v;
                self.wram_at = self.wram_at + 1 & 0x1FFFF;
            }
            r @ 0x2181..=0x2183 => {
                let k = (r - 0x2181) * 8;
                self.wram_at = (self.wram_at & !(0xFF << k) | (v as u32) << k) & 0x1FFFF;
            }
            0x4016 => {
                self.cpu_latch = v & 1 != 0;
                self.latch_ports();
            }
            0x4200 => {
                self.joy_on = v & 1 != 0;
                if self.joy_step == 0 {
                    self.joy_latch = self.joy_on;
                    self.latch_ports();
                } else if !self.joy_on && self.joy_step >= 2 {
                    self.joy_step = 33;
                }
                self.irq_mode = v >> 4 & 3;
                if self.irq_mode == 2 && self.irq_line {
                    self.irq_edge = true;
                } else if self.irq_mode == 0 {
                    (self.irq_line, self.irq_edge) = (false, false);
                }
                let on = v & 0x80 != 0;
                if on && !self.nmi_on && self.nmi_line {
                    self.nmi_edge = true;
                }
                self.nmi_on = on;
                self.irq_lock = true;
                self.next = 0;
            }
            0x4201 => {
                if self.pio & 0x80 != 0 && v & 0x80 == 0 {
                    self.ppu.h = self.h;
                    self.ppu.latch(self.ppu.dot(), self.v);
                }
                self.pio = v;
                self.ppu.pio = v & 0x80 != 0;
            }
            0x4202 => self.mul[0] = v,
            0x4203 => {
                self.rdmpy = 0;
                if self.mul_left == 0 && self.div_left == 0 {
                    self.mul[1] = v;
                    self.rddiv = u16::from_le_bytes(self.mul);
                    (self.mul_left, self.shift) = (8, v as u32);
                }
            }
            0x4204 => self.div = self.div & 0xFF00 | v as u16,
            0x4205 => self.div = self.div & 0xFF | (v as u16) << 8,
            0x4206 => {
                self.rdmpy = self.div;
                if self.mul_left == 0 && self.div_left == 0 {
                    (self.div_left, self.shift) = (16, (v as u32) << 16);
                }
            }
            r @ 0x4207..=0x420A => {
                if r < 0x4209 {
                    let t = (self.htime >> 2).wrapping_sub(1) & 0x1FF;
                    let t = if r == 0x4207 { t & 0x100 | v as u32 } else { t & 0xFF | (v as u32 & 1) << 8 };
                    self.htime = (t + 1) << 2;
                } else {
                    let t = self.vtime;
                    self.vtime = if r == 0x4209 { t & 0x100 | v as u32 } else { t & 0xFF | (v as u32 & 1) << 8 };
                }
                self.poll_irq();
                self.next = 0;
            }
            0x420B => {
                self.channels.iter_mut().enumerate().for_each(|(i, c)| c.dma = v >> i & 1 != 0);
                self.dma_pending |= v != 0;
            }
            0x420C => self.channels.iter_mut().enumerate().for_each(|(i, c)| c.hdma = v >> i & 1 != 0),
            0x420D => self.speed = if v & 1 != 0 { 6 } else { 8 },
            r @ 0x4300..=0x437F => {
                let c = &mut self.channels[r as usize >> 4 & 7];
                let (w, high) = (v as u16, (v as u16) << 8);
                match r & 15 {
                    0 => c.control = v,
                    1 => c.target = v,
                    2 => c.source = c.source & 0xFF00 | w,
                    3 => c.source = c.source & 0xFF | high,
                    4 => c.source_bank = v,
                    5 => c.size = c.size & 0xFF00 | w,
                    6 => c.size = c.size & 0xFF | high,
                    7 => c.indirect_bank = v,
                    8 => c.table = c.table & 0xFF00 | w,
                    9 => c.table = c.table & 0xFF | high,
                    10 => c.lines = v,
                    11 | 15 => c.unknown = v,
                    _ => {}
                }
                self.cart.dma_register(r, v);
            }
            0x2000..=0x20FF | 0x2184..=0x3FFF | 0x4400..=0x5FFF => {
                self.sync_cart();
                self.cart.io_write(a, v);
            }
            _ => {}
        }
    }

    fn wait(&self, a: u32) -> u32 {
        if a & 0x408000 != 0 {
            return if a & 0x800000 != 0 { self.speed } else { 8 };
        }
        if (a + 0x6000) & 0x4000 != 0 {
            return 8;
        }
        if a.wrapping_sub(0x4000) & 0x7E00 != 0 { 6 } else { 12 }
    }
}

impl Bus for Hw {
    fn read(&mut self, a: u32) -> u8 {
        self.cycle = self.wait(a);
        self.cart.mar = a;
        self.dma_edge();
        self.step(self.cycle - 4);
        let v = self.get(a);
        let v = self.cheats.byte(a, v);
        self.step(4);
        self.arithmetic();
        // Les registres internes du processeur ne passent pas par le bus.
        if a & 0x40FC00 != 0x4000 {
            self.open = v;
        }
        v
    }
    fn write(&mut self, a: u32, v: u8) {
        self.arithmetic();
        self.cycle = self.wait(a);
        self.cart.mar = a;
        self.dma_edge();
        self.step(self.cycle);
        self.open = v;
        self.set(a, v);
    }
    fn idle(&mut self) {
        self.cycle = 6;
        self.dma_edge();
        self.step(6);
        self.arithmetic();
    }
    fn last(&mut self, p: u8) {
        self.wake = false;
        if self.irq_lock {
            return;
        }
        if std::mem::take(&mut self.nmi_edge) {
            (self.nmi, self.pending, self.wake) = (true, true, true);
        }
        if self.irq_edge || self.cart.irq {
            self.irq_edge = false;
            self.wake = true;
            if p & cpu_65816::I == 0 {
                (self.irq, self.pending) = (true, true);
            }
        }
    }
    fn pending(&self) -> bool {
        self.pending
    }
    fn woken(&mut self) -> bool {
        self.wake
    }
}
