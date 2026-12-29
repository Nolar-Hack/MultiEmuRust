//! MMC5, la plus complexe des puces de Nintendo : pages fines, partage d'écran, son, calcul.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use crate::apu::{Envelope, LENGTHS, pulse_wave};
use crate::cart::Cart;
use emu_core::persist;

#[derive(Default, Clone, Copy)]
struct Pulse {
    envelope: Envelope,
    length: u8,
    counter: u16,
    duty: u8,
    step: u8,
    period: u16,
}
persist!(Pulse { envelope, length, counter, duty, step, period });

impl Pulse {
    fn write(&mut self, r: u16, v: u8) {
        match r {
            0 => {
                self.envelope.set(v);
                self.duty = v >> 6;
            }
            2 => self.period = self.period & 0x700 | v as u16,
            3 => {
                self.period = self.period & 0xFF | (v as u16 & 7) << 8;
                (self.step, self.envelope.reload) = (0, true);
                self.length = LENGTHS[v as usize >> 3];
            }
            _ => {}
        }
    }
    fn frame(&mut self) {
        if !self.envelope.looping {
            self.length = self.length.saturating_sub(1);
        }
        self.envelope.clock();
    }
    fn clock(&mut self) -> u8 {
        if self.length == 0 {
            return 0;
        }
        let out = if pulse_wave(self.duty, self.step) { self.envelope.volume() } else { 0 };
        if self.counter == 0 {
            self.counter = (self.period + 1) * 2;
            self.step = self.step.wrapping_sub(1) & 7;
        }
        self.counter -= 1;
        out
    }
}

pub struct Mmc5 {
    pub irq: bool,
    exram: Vec<u8>,
    pulses: [Pulse; 2],
    pcm_read: bool,
    pcm_irq_on: bool,
    pcm_irq: bool,
    dac: u8,
    prg_mode: u8,
    chr_mode: u8,
    protect: [u8; 2],
    exram_mode: u8,
    tables: u8,
    fill_tile: u8,
    fill_color: u8,
    ram_page: u8,
    prg: [u8; 4],
    sprite_bank: [u16; 8],
    back_bank: [u16; 4],
    chr_high: u16,
    split: bool,
    split_right: bool,
    split_tile: u8,
    split_scroll: u8,
    split_bank: u8,
    compare: u8,
    line_on: bool,
    line_irq: bool,
    factors: [u8; 2],
    timer: u16,
    timer_irq: bool,
    divider: i32,
    idle: u8,
    in_frame: bool,
    vcounter: u16,
    hcounter: u16,
    last: u16,
    same: u8,
    back_active: bool,
    tall: bool,
    ex_bank: u32,
    ex_color: u8,
    split_now: bool,
    split_v: u16,
    split_h: u16,
    small: bool,
}
persist!(Mmc5 {
    irq, exram, pulses, pcm_read, pcm_irq_on, pcm_irq, dac, prg_mode, chr_mode, protect, exram_mode, tables, fill_tile,
    fill_color, ram_page, prg, sprite_bank, back_bank, chr_high, split, split_right, split_tile, split_scroll,
    split_bank, compare, line_on, line_irq, factors, timer, timer_irq, divider, idle, in_frame, vcounter, hcounter, last,
    same, back_active, tall, ex_bank, ex_color, split_now, split_v, split_h,
});

impl Mmc5 {
    pub fn new(ram: usize) -> Self {
        Self {
            irq: false, exram: vec![0xFF; 0x400], pulses: Default::default(), pcm_read: false, pcm_irq_on: false,
            pcm_irq: false, dac: 0, prg_mode: 3, chr_mode: 0, protect: [0; 2], exram_mode: 0, tables: 0, fill_tile: 0,
            fill_color: 0, ram_page: 0, prg: [0, 0, 0, 0xFF], sprite_bank: [0; 8], back_bank: [0; 4], chr_high: 0,
            split: false, split_right: false, split_tile: 0, split_scroll: 0, split_bank: 0, compare: 0, line_on: false,
            line_irq: false, factors: [0; 2], timer: 0, timer_irq: false, divider: 1, idle: 0, in_frame: false,
            vcounter: 0, hcounter: 0, last: 0, same: 0, back_active: false, tall: false, ex_bank: 0, ex_color: 0,
            split_now: false, split_v: 0, split_h: 0, small: ram == 0x4000,
        }
    }

    pub fn clock(&mut self) {
        if self.idle > 0 {
            self.idle -= 1;
            self.in_frame &= self.idle > 0;
        }
        if self.timer > 0 {
            self.timer -= 1;
            self.timer_irq |= self.timer == 0;
        }
        self.divider -= 2;
        if self.divider <= 0 {
            self.divider += 14915;
            self.pulses.iter_mut().for_each(Pulse::frame);
        }
        self.irq = self.line_irq && self.line_on || self.pcm_irq && self.pcm_irq_on || self.timer_irq;
    }
    /// Somme des deux carrés, et convertisseur.
    pub fn sound(&mut self) -> (u8, u8) {
        (self.pulses[0].clock() + self.pulses[1].clock(), self.dac)
    }

    fn scanline(&mut self) {
        self.hcounter = 0;
        if self.in_frame {
            self.vcounter += 1;
            self.line_irq |= self.vcounter == self.compare as u16;
        } else {
            (self.in_frame, self.line_irq, self.vcounter) = (true, false, 0);
        }
    }

    fn ram_at(&self, a: u16) -> usize {
        // Deux puces de 8 Kio se choisissent par le bit 2.
        let page = if self.small { self.ram_page >> 2 & 1 } else { self.ram_page & 7 };
        page as usize * 0x2000 + (a as usize & 0x1FFF)
    }
    fn writable(&self) -> bool {
        self.protect == [2, 1]
    }
    /// Page de 8 Kio et bit « mémoire morte ».
    fn program(&self, a: u16) -> (bool, usize) {
        let slot = a as usize >> 13 & 3;
        let p = self.prg;
        let bank = match (self.prg_mode, slot) {
            (0, _) => p[3] & !3 | slot as u8,
            (1, 0 | 1) => p[1] & !1 | slot as u8,
            (1, _) => p[3] & !1 | slot as u8 & 1,
            (2, 0 | 1) => p[1] & !1 | slot as u8,
            _ => p[slot],
        };
        (bank & 0x80 != 0, (bank as usize & 0x7F) * 0x2000 + (a as usize & 0x1FFF))
    }

    fn sprite_at(&self, a: u16) -> usize {
        let shift = 13 - self.chr_mode;
        let slot = a as usize >> 10 & 7 | (1 << (3 - self.chr_mode)) - 1;
        (self.sprite_bank[slot] as usize) << shift | a as usize & ((1 << shift) - 1)
    }
    fn back_at(&self, a: u16) -> usize {
        let shift = 13 - self.chr_mode;
        let slot = (a as usize & 0xFFF) >> 10 | (1 << (3 - self.chr_mode)) - 1;
        (self.back_bank[slot & 3] as usize) << shift | a as usize & 0xFFF & ((1 << shift) - 1)
    }
}

impl Cart {
    pub(crate) fn mmc5_read(&mut self, a: u16, open: u8) -> u8 {
        let m = &mut self.mmc5;
        match a {
            0x5010 => (m.pcm_read as u8) | ((std::mem::take(&mut m.pcm_irq) && m.pcm_irq_on) as u8) << 7,
            0x5015 => (m.pulses[0].length > 0) as u8 | ((m.pulses[1].length > 0) as u8) << 1,
            0x5204 => (m.in_frame as u8) << 6 | (std::mem::take(&mut m.line_irq) as u8) << 7,
            0x5205 | 0x5206 => ((m.factors[0] as u16 * m.factors[1] as u16) >> ((a - 0x5205) * 8)) as u8,
            0x5209 => (std::mem::take(&mut m.timer_irq) as u8) << 7,
            0x5C00..=0x5FFF if m.exram_mode >= 2 => m.exram[a as usize & 0x3FF],
            0x6000..=0x7FFF if !self.ram.is_empty() => self.ram[m.ram_at(a) % self.ram.len()],
            0x8000.. => {
                let (rom, at) = m.program(a);
                let mem = if rom { &self.prg } else { &self.ram };
                let v = if mem.is_empty() { open } else { mem[at % mem.len()] };
                if m.pcm_read && a < 0xC000 {
                    m.dac = v;
                }
                v
            }
            _ => open,
        }
    }

    pub(crate) fn mmc5_write(&mut self, a: u16, v: u8) {
        let m = &mut self.mmc5;
        let on = |b: u8| v >> b & 1 != 0;
        let wide = m.chr_high << 8 | v as u16;
        match a {
            0x2000 => m.tall = on(5),
            0x2001 => m.in_frame &= v & 0x18 != 0,
            0x5000..=0x5007 => m.pulses[a as usize >> 2 & 1].write(a & 3, v),
            0x5010 => (m.pcm_read, m.pcm_irq_on) = (on(0), on(7)),
            0x5011 if !m.pcm_read => if v == 0 { m.pcm_irq = true } else { m.dac = v },
            0x5100 => m.prg_mode = v & 3,
            0x5101 => m.chr_mode = v & 3,
            0x5102 | 0x5103 => m.protect[a as usize & 1] = v & 3,
            0x5104 => m.exram_mode = v & 3,
            0x5105 => m.tables = v,
            0x5106 => m.fill_tile = v,
            0x5107 => m.fill_color = (v & 3) * 0x55,
            0x5113 => m.ram_page = v,
            0x5114..=0x5117 => m.prg[a as usize & 3] = v | if a == 0x5117 { 0x80 } else { 0 },
            0x5120..=0x5127 => (m.sprite_bank[a as usize & 7], m.back_active) = (wide, false),
            0x5128..=0x512B => (m.back_bank[a as usize & 3], m.back_active) = (wide, true),
            0x5130 => m.chr_high = v as u16 & 3,
            0x5200 => (m.split_tile, m.split_right, m.split) = (v & 31, on(6), on(7)),
            0x5201 => m.split_scroll = v,
            0x5202 => m.split_bank = v,
            0x5203 => m.compare = v,
            0x5204 => m.line_on = on(7),
            0x5205 | 0x5206 => m.factors[a as usize & 1] = v,
            0x5209 => m.timer = m.timer & 0xFF00 | v as u16,
            0x520A => m.timer = m.timer & 0xFF | (v as u16) << 8,
            0x5C00..=0x5FFF => match m.exram_mode {
                0 | 1 => m.exram[a as usize & 0x3FF] = if m.in_frame { v } else { 0 },
                2 => m.exram[a as usize & 0x3FF] = v,
                _ => {}
            },
            0x6000.. => {
                let at = if a < 0x8000 { m.ram_at(a) } else {
                    let (rom, at) = m.program(a);
                    if rom {
                        return;
                    }
                    at
                };
                if m.writable() && !self.ram.is_empty() {
                    let at = at % self.ram.len();
                    self.dirty |= self.ram[at] != v;
                    self.ram[at] = v;
                }
            }
            _ => {}
        }
    }

    fn mmc5_name(&self, a: u16) -> u8 {
        let (m, low) = (&self.mmc5, a as usize & 0x3FF);
        let color = m.hcounter & 2 != 0;
        if m.split_now {
            let (v, h) = (m.split_v as usize, m.split_h as usize);
            return m.exram[(if color { v / 32 * 8 + h / 32 + 0x3C0 } else { v / 8 * 32 + h / 8 }) & 0x3FF];
        }
        match m.tables >> (a >> 10 & 3) * 2 & 3 {
            n @ 0..=1 => self.ciram[n as usize * 0x400 + low],
            2 => if m.exram_mode < 2 { m.exram[low] } else { 0 },
            _ => if color { m.fill_color } else { m.fill_tile },
        }
    }
    fn mmc5_chr(&self, at: usize) -> u8 {
        self.chr[at % self.chr.len()]
    }

    pub(crate) fn mmc5_fetch(&mut self, a: u16) -> u8 {
        let table = a & 0x2000 != 0;
        let m = &mut self.mmc5;
        m.idle = 3;
        if table {
            // Deux lectures inutiles de la même case marquent la fin d'une ligne.
            if m.last != a {
                m.same = 0;
            } else {
                m.same = m.same.saturating_add(1);
                if m.same >= 2 {
                    m.scanline();
                }
            }
            m.last = a;
        }
        if !m.in_frame {
            m.split_now = false;
            if table {
                return self.mmc5_name(a);
            }
            let at = if m.back_active { m.back_at(a) } else { m.sprite_at(a) };
            return self.mmc5_chr(at);
        }
        let back = !(256..320).contains(&m.hcounter);
        let v = match m.hcounter & 7 {
            0 => {
                m.split_h = if m.hcounter >= 320 { m.hcounter - 320 } else { m.hcounter + 16 };
                m.split_v = (m.vcounter + m.split_scroll as u16) & 0xFF;
                if m.split_v >= 240 {
                    m.split_v -= 240;
                }
                m.split_now = m.split && back && m.exram_mode < 2 && (m.split_h / 8 >= m.split_tile as u16) == m.split_right;
                let e = m.exram[a as usize & 0x3FF];
                (m.ex_bank, m.ex_color) = ((m.chr_high as u32) << 6 | e as u32 & 63, (e >> 6) * 0x55);
                self.mmc5_name(a)
            }
            2 => if back && m.exram_mode == 1 { m.ex_color } else { self.mmc5_name(a) },
            _ => {
                let at = if back && m.exram_mode == 1 {
                    (m.ex_bank as usize) << 12 | a as usize & 0xFFF
                } else if m.split_now {
                    (m.split_bank as usize) << 12 | a as usize & 0xFF8 | m.split_v as usize & 7
                } else if if m.tall { back } else { m.back_active } {
                    m.back_at(a)
                } else {
                    m.sprite_at(a)
                };
                self.mmc5_chr(at)
            }
        };
        self.mmc5.hcounter += 2;
        v
    }

    /// Lecture par le processeur, hors du dessin.
    pub(crate) fn read_data(&mut self, a: u16) -> u8 {
        let m = &self.mmc5;
        match (self.mapper, a & 0x2000 != 0) {
            (5, true) => self.mmc5_name(a),
            (5, false) => self.mmc5_chr(if m.back_active { m.back_at(a) } else { m.sprite_at(a) }),
            _ => self.read_chr(a),
        }
    }
    pub(crate) fn peek_sprite(&self, a: u16) -> u8 {
        if self.mapper == 5 { self.mmc5_chr(self.mmc5.sprite_at(a)) } else { self.peek_chr(a) }
    }

    pub(crate) fn mmc5_table(&mut self, a: u16, v: u8) {
        let low = a as usize & 0x3FF;
        match self.mmc5.tables >> (a >> 10 & 3) * 2 & 3 {
            n @ 0..=1 => self.ciram[n as usize * 0x400 + low] = v,
            2 => self.mmc5.exram[low] = v,
            _ => {}
        }
    }
}
