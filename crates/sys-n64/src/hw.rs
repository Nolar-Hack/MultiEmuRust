//! Tout ce qui entoure le processeur : mémoires, minuteries, son, manettes, cartouche.
//!
//! Comportement d'après ares (voir THIRD-PARTY.md). Le temps se compte en cycles du processeur
//! principal, à 93,75 MHz.

use crate::duo::{Desk, Duo};
use crate::ram::{Ram, persist_list};
use crate::rdp::{Look, Rdp};
use crate::rsp::Rsp;
use crate::save::{Flash, Save};
use std::collections::VecDeque;
use std::sync::Arc;

pub const CLOCK: u64 = 93_750_000;

/// Qui demande l'attention du processeur.
pub const SP: u32 = 1;
pub const SI: u32 = 2;
pub const AI: u32 = 4;
pub const VI: u32 = 8;
pub const PI: u32 = 16;
pub const DP: u32 = 32;

/// Ce qui est prévu plus tard.
#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Event { Field, Line, Compare, Sound, Cart, Serial, Rsp, Drawn, Chip }
const EVENTS: usize = 9;
const NEVER: u64 = u64::MAX;

pub struct Pif {
    pub ram: [u8; 64],
    /// Le jeu a préparé une liste de questions aux manettes.
    ask: bool,
    /// Touches et stick de chaque manette, comme la console les lit ; rien si débranchée.
    pub pads: [Option<u32>; 4],
    /// Ce qui est enfiché dans chaque manette : rien, carte mémoire, vibreur.
    pub plug: [u8; 4],
    pub shaking: [bool; 4],
    pub shook: bool,
}

#[derive(Default)]
pub struct Sound {
    addr: [u32; 2],
    len: [u32; 2],
    count: u8,
    on: bool,
    rate: u32,
    since: u64,
    /// Sons lus, pas encore entendus.
    queue: VecDeque<i16>,
    place: f64,
    last: [i16; 4],
}

pub struct Hw {
    pub now: u64,
    pub next: u64,
    due: [u64; EVENTS],
    pub check: bool,
    pub ram: Arc<Ram>,
    pub rom: Vec<u8>,
    pub save: Save,
    pub flash: Flash,
    /// Le coprocesseur et la puce de dessin.
    pub duo: Desk,
    pub pif: Pif,
    pub snd: Sound,
    pub mi_irq: u32,
    pub mi_mask: u32,
    mi_mode: u32,
    count_base: u32,
    compare: u32,
    pub vi: [u32; 14],
    pub field: u32,
    field_start: u64,
    pub field_time: u64,
    /// Une image de plus est finie.
    pub frame: bool,
    pi: [u32; 13],
    pi_busy: bool,
    pi_latch: u32,
    si_addr: u32,
    si_busy: bool,
    ri: [u32; 8],
    /// Le RSP a pris de l'avance : le jeu doit encore le croire au travail.
    rsp_busy: bool,
    /// La fin de la peinture a déjà été retardée une fois.
    late: bool,
    /// Zones que la puce de dessin peint encore alors que le jeu les croit finies, et leur étendue.
    painting: Vec<(u32, u32)>,
    pub guard: (u32, u32),
    /// Fin de la mémoire, avec ou sans l'extension.
    pub top: u32,
    /// Le programme a peut-être changé en mémoire.
    pub renewed: bool,
    /// Morceaux de mémoire récrits par la cartouche depuis le dernier relevé.
    pub written: Vec<(u32, u32)>,
}

impl emu_core::Persist for Hw {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        use emu_core::Persist as P;
        self.duo.get().rdp.persist(s);
        (self.painting.clear(), self.guard = (0, 0), self.renewed = true);
        self.ram.0.persist(s);
        (P::persist(&mut self.now, s), P::persist(&mut self.next, s), self.due.persist(s), self.check.persist(s));
        (self.save.persist(s), self.flash.persist(s), self.duo.get().rsp.persist(s), self.pif.persist(s), self.snd.persist(s));
        (self.mi_irq.persist(s), self.mi_mask.persist(s), self.mi_mode.persist(s), self.count_base.persist(s), self.compare.persist(s));
        (self.vi.persist(s), self.field.persist(s), self.field_start.persist(s), self.frame.persist(s), self.pi.persist(s), self.pi_busy.persist(s));
        if s.loading() { self.duo.get().rsp.relearn() }
        (self.pi_latch.persist(s), self.si_addr.persist(s), self.si_busy.persist(s), self.ri.persist(s), self.rsp_busy.persist(s), self.late.persist(s));
    }
}
impl emu_core::Persist for Pif {
    fn persist(&mut self, s: &mut emu_core::StateIo) { self.ram.persist(s); self.ask.persist(s); self.shaking.persist(s) }
}
impl Default for Pif {
    fn default() -> Self { Self { ram: [0; 64], ask: false, pads: [None; 4], plug: [0; 4], shaking: [false; 4], shook: false } }
}
impl emu_core::Persist for Sound {
    fn persist(&mut self, s: &mut emu_core::StateIo) {
        let mut q: Vec<u16> = self.queue.iter().map(|v| *v as u16).collect();
        persist_list(&mut q, s);
        if s.loading() { self.queue = q.into_iter().map(|v| v as i16).collect() }
        (self.addr.persist(s), self.len.persist(s), self.count.persist(s), self.on.persist(s), self.rate.persist(s), self.since.persist(s), self.place.persist(s), self.last.persist(s));
    }
}

/// Instructions que le RSP fait d'une traite.
const SLICE: u32 = 30_000;

impl Hw {
    pub fn new(rom: Vec<u8>, save: Save, pal: bool, look: Look) -> Self {
        let ram = Arc::new(Ram::new());
        let field_time = if pal { CLOCK / 50 } else { CLOCK * 1001 / 60_000 };
        let mut h = Self {
            now: 0, next: 0, due: [NEVER; EVENTS], check: false, duo: Desk::new(Duo { rsp: Rsp::new(), rdp: Rdp::new(ram.clone(), look) }, ram.clone(), SLICE), ram, rom, save, flash: Flash::default(), pif: Pif::default(), snd: Sound::default(),
            mi_irq: 0, mi_mask: 0, mi_mode: 0, count_base: 0, compare: 0, vi: [0; 14], field: 0, field_start: 0, field_time, frame: false, pi: [0; 13], pi_busy: false, pi_latch: 0,
            si_addr: 0, si_busy: false, ri: [0; 8], rsp_busy: false, late: false, painting: vec![], guard: (0, 0), top: 0x80_0000, renewed: false, written: vec![],
        };
        h.snd.rate = 44100;
        h.vi[3] = 0x3FF;
        h.vi[6] = if pal { 625 } else { 525 };
        h.ri[3] = 0x14;
        h.at(Event::Field, field_time);
        h.set_compare(0);
        // La vitesse de la cartouche est écrite dans ses quatre premiers octets.
        if let Some(&[_, a, b, c]) = h.rom.first_chunk::<4>() { (h.pi[5], h.pi[6], h.pi[7], h.pi[8]) = (c as u32, b as u32, a as u32 & 15, a as u32 >> 4 & 3) }
        h
    }

    pub fn at(&mut self, e: Event, t: u64) { self.due[e as usize] = t; self.next = self.next.min(t) }
    pub fn after(&mut self, e: Event, d: u64) { self.at(e, self.now + d) }
    pub fn raise(&mut self, who: u32) { self.mi_irq |= who; self.poke() }
    pub fn lower(&mut self, who: u32) { self.mi_irq &= !who; self.poke() }
    fn poke(&mut self) { self.check = true; self.next = self.next.min(self.now) }

    pub fn count(&self) -> u32 { ((self.now / 2) as u32).wrapping_add(self.count_base) }
    pub fn set_count(&mut self, v: u32) {
        // Le tout premier appel vient du démarrage. La vraie console passe ensuite un bon moment à
        // régler sa mémoire, ce que nous sautons ; des jeux comptent dessus.
        let v = if self.now < 100_000 { v.wrapping_add(0x80_0000) } else { v };
        self.count_base = v.wrapping_sub((self.now / 2) as u32);
        self.set_compare(self.compare)
    }
    pub fn set_compare(&mut self, v: u32) {
        self.compare = v;
        let left = v.wrapping_sub(self.count());
        let left = if left == 0 { 1 << 32 } else { left as u64 };
        self.at(Event::Compare, self.now / 2 * 2 + left * 2);
    }

    /// Fait ce qui est arrivé à échéance. Vrai si le compteur du processeur a sonné.
    pub fn tick(&mut self) -> bool {
        let mut bell = false;
        for e in 0..EVENTS {
            let t = self.due[e];
            if t > self.now { continue }
            self.due[e] = NEVER;
            match e {
                0 => {
                    self.frame = true;
                    self.field_start = t;
                    self.field ^= 1;
                    self.due[0] = t + self.field_time;
                    self.line_event(t);
                }
                1 => self.raise(VI),
                2 => { bell = true; self.due[2] = t + (1 << 33) }
                3 => self.sound_done(t),
                4 => { self.pi_busy = false; self.raise(PI) }
                5 => { self.si_busy = false; self.raise(SI) }
                6 => self.rsp_turn(),
                // La peinture finit après le calcul qui l'a demandée, et des jeux y comptent. Notre
                // coprocesseur avance par tranches : on lui laisse le temps de dire qu'il a fini.
                7 if self.rsp_busy && !self.late => { self.late = true; self.due[7] = t + SLICE as u64 * 3 / 2 + 100 }
                7 => {
                    self.late = false;
                    self.duo.get().rdp.busy(&mut self.painting);
                    self.set_guard();
                    self.raise(DP);
                }
                _ => { self.flash.finish(); self.save.busy = false }
            }
        }
        self.next = self.due.iter().copied().min().unwrap_or(NEVER);
        bell
    }
    fn set_guard(&mut self) {
        let (a, b) = self.painting.iter().fold((!0, 0), |g, p| (g.0.min(p.0), g.1.max(p.1)));
        self.guard = if a < b { (a, b - a) } else { (0, 0) };
    }
    /// Le jeu touche à la mémoire entre ces deux adresses : si on y peint encore, on finit d'abord.
    #[cold]
    #[inline(never)]
    pub fn settle(&mut self, a: u32, b: u32) {
        if !self.painting.iter().any(|p| p.0 < b && a < p.1) { return }
        self.duo.get().rdp.wait_at(a, b);
        self.painting.retain(|p| p.0 >= b || a >= p.1);
        self.set_guard();
    }
    fn line_event(&mut self, start: u64) {
        let (lines, at) = (self.vi[6].max(1) as u64, (self.vi[3] & 0x3FF) as u64);
        self.due[Event::Line as usize] = if at < lines { start + self.field_time * at / lines } else { NEVER };
        self.next = self.next.min(self.due[Event::Line as usize]);
    }

    fn rsp_turn(&mut self) {
        let r = &mut self.duo.get().rsp;
        let (halt, lower) = (r.halt, std::mem::take(&mut r.lower));
        let irq = std::mem::take(&mut r.irq);
        if lower { self.lower(SP) }
        self.drawing();
        self.rsp_busy = !halt;
        if irq { self.raise(SP) }
        if halt { return }
        self.duo.go();
        self.after(Event::Rsp, SLICE as u64 * 3 / 2);
    }
    /// Le jeu apprend que l'image est peinte après un temps voisin de celui de la console.
    fn drawing(&mut self) {
        let p = &mut self.duo.get().rdp;
        if std::mem::take(&mut p.sync) { let w = std::mem::take(&mut p.work); self.after(Event::Drawn, 1000 + w * 3 / 2) }
    }

    // --- Lectures et écritures hors de la mémoire principale ---

    pub fn read(&mut self, a: u32) -> u32 {
        match a >> 20 {
            0x00..=0x3E => 0,
            0x3F => 0,
            0x40 => match a >> 16 & 15 {
                0..=3 => { let i = a as usize & 0xFFC; let r = &self.duo.get().rsp; if a & 0x1000 != 0 { r.imem[i / 4] } else { u32::from_be_bytes(r.dmem[i..i + 4].try_into().unwrap()) } }
                4..=7 => { let v = self.duo.get().rsp.read(a >> 2); if a >> 2 & 7 == 4 && self.rsp_busy { v & !3 } else { v } }
                8 => self.duo.get().rsp.pc,
                _ => 0,
            },
            0x41 => self.duo.get().rdp.read(a >> 2),
            0x43 => match a >> 2 & 3 { 0 => self.mi_mode, 1 => 0x0202_0102, 2 => self.mi_irq, _ => self.mi_mask },
            0x44 => {
                let r = (a >> 2 & 15) as usize;
                if r == 4 {
                    let lines = self.vi[6].max(1) as u64;
                    let l = (self.now.saturating_sub(self.field_start) * lines / self.field_time).min(lines - 1) as u32;
                    return l & !1 | if self.vi[0] & 0x40 != 0 { self.field } else { 0 };
                }
                self.vi.get(r).copied().unwrap_or(0)
            }
            0x45 => if a >> 2 & 7 == 3 {
                0x0110_0000 | (self.snd.count > 1) as u32 * 0x8000_0001 | (self.snd.on as u32) << 25 | ((self.snd.count > 0) as u32) << 30
            } else { self.sound_left() },
            0x46 => match a >> 2 & 15 { 4 => self.pi_busy as u32 | ((self.mi_irq & PI != 0) as u32) << 3, 0 => self.pi[0], 1 => self.pi[1], 2 | 3 => 0x7F, r => self.pi.get(r as usize).copied().unwrap_or(0) },
            0x47 => self.ri[(a >> 2 & 7) as usize],
            0x48 => match a >> 2 & 7 { 0 => self.si_addr, 6 => self.si_busy as u32 | ((self.mi_irq & SI != 0) as u32) << 12, _ => 0 },
            0x50..=0x7F => 0xFFFF_FFFF,
            0x80..=0xFF => { let o = a - 0x800_0000; if self.save.flash { self.flash.word(&self.save, o) } else { self.save.word(o) } }
            0x100..=0x1FB => { let o = (a - 0x1000_0000) as usize & !3; self.rom.get(o..o + 4).map_or((a & 0xFFFF) << 16 | a & 0xFFFF, |b| u32::from_be_bytes(b.try_into().unwrap())) }
            0x1FC => if a & 0xFC0 == 0x7C0 { let i = a as usize & 0x3C; u32::from_be_bytes(self.pif.ram[i..i + 4].try_into().unwrap()) } else { 0 },
            _ => 0,
        }
    }

    /// `mask` : les octets vraiment écrits.
    pub fn write(&mut self, a: u32, v: u32, mask: u32) {
        match a >> 20 {
            0x40 => match a >> 16 & 15 {
                0..=3 => {
                    // Cette mémoire ne connaît que les mots entiers.
                    let i = a as usize & 0xFFC;
                    let r = &mut self.duo.get().rsp;
                    if a & 0x1000 != 0 { r.teach(i / 4, v) } else { r.dmem[i..i + 4].copy_from_slice(&v.to_be_bytes()) }
                }
                4..=7 => {
                    let r = a >> 2 & 7;
                    if r != 4 { let Duo { rsp, rdp } = self.duo.get(); return rsp.write(r, v, &self.ram, rdp) }
                    match v >> 3 & 3 { 1 => self.lower(SP), 2 => self.raise(SP), _ => {} }
                    let Duo { rsp: r, rdp } = self.duo.get();
                    let was = r.halt;
                    r.write(4, v & !0x18, &self.ram, rdp);
                    let starts = was && !r.halt;
                    if starts { self.after(Event::Rsp, 0) }
                }
                8 => self.duo.get().rsp.set_pc(v),
                _ => {}
            },
            0x41 => { let Duo { rsp, rdp } = self.duo.get(); rdp.write(a >> 2, v, &self.ram, &rsp.dmem); self.drawing() }
            0x43 => match a >> 2 & 3 {
                0 => { self.mi_mode = v & 0x7F; if v & 0x800 != 0 { self.lower(DP) } }
                3 => { for k in 0..6 { match v >> (k * 2) & 3 { 1 => self.mi_mask &= !(1 << k), 2 => self.mi_mask |= 1 << k, _ => {} } } self.poke() }
                _ => {}
            },
            0x44 => {
                let r = (a >> 2 & 15) as usize;
                if r == 4 { return self.lower(VI) }
                if r < 14 {
                    self.vi[r] = v;
                    if r == 3 || r == 6 {
                        let (start, now) = (self.field_start, self.now);
                        self.line_event(start);
                        if self.due[Event::Line as usize] <= now { self.due[Event::Line as usize] = NEVER }
                    }
                }
            }
            0x45 => match a >> 2 & 7 {
                0 => if self.snd.count < 2 { self.snd.addr[self.snd.count as usize] = v & 0xFF_FFF8 },
                1 => {
                    let n = self.snd.count as usize;
                    if n < 2 {
                        self.snd.len[n] = v & 0x3_FFF8;
                        self.snd.count += 1;
                        if n == 0 { self.raise(AI); self.sound_start(self.now) }
                    }
                }
                2 => self.snd.on = v & 1 != 0,
                3 => self.lower(AI),
                4 => self.snd.rate = (if self.field_time > 1_700_000 { 49_656_530 } else { 48_681_812 }) / ((v & 0x3FFF) + 1).max(500),
                _ => {}
            },
            0x46 => {
                let r = (a >> 2 & 15) as usize;
                match r {
                    0 => self.pi[0] = v & 0xFF_FFFE,
                    1 => self.pi[1] = v & !1,
                    2 => self.cart_write((v & 0xFF_FFFF) + 1),
                    3 => self.cart_read((v & 0xFF_FFFF) + 1),
                    4 => {
                        if v & 1 != 0 { self.pi_busy = false; self.due[Event::Cart as usize] = NEVER }
                        if v & 2 != 0 { self.lower(PI) }
                    }
                    5..=12 => self.pi[r] = v & 0xFF,
                    _ => {}
                }
            }
            0x47 => self.ri[(a >> 2 & 7) as usize] = v,
            0x48 => match a >> 2 & 7 {
                0 => self.si_addr = v & 0xFF_FFF8,
                1 => {
                    if self.pif.ask { self.ask() }
                    for i in 0..16 { let o = i * 4; self.ram.w32(self.si_addr + o as u32, u32::from_be_bytes(self.pif.ram[o..o + 4].try_into().unwrap())) }
                    self.serial();
                }
                4 => {
                    for i in 0..16 { let o = i * 4; self.pif.ram[o..o + 4].copy_from_slice(&self.ram.r32(self.si_addr + o as u32).to_be_bytes()) }
                    self.pif_command();
                    self.serial();
                }
                6 => self.lower(SI),
                _ => {}
            },
            0x80..=0xFF => { let o = a - 0x800_0000; if self.save.flash { let d = self.flash.command(&mut self.save, o, v); if d > 0 { self.after(Event::Chip, d) } } else { self.save.store(o, v, mask) } }
            0x100..=0x1FB => self.pi_latch = v,
            0x1FC if a & 0xFC0 == 0x7C0 => {
                let i = a as usize & 0x3C;
                self.pif.ram[i..i + 4].copy_from_slice(&v.to_be_bytes());
                if i == 0x3C { self.pif_command() }
                self.serial();
            }
            _ => {}
        }
    }

    // --- Cartouche ---

    fn cart_read(&mut self, len: u32) {
        let (mut to, from) = (self.pi[0], self.pi[1]);
        self.settle(to, to + len);
        if self.written.len() < 64 { self.written.push((to, len)) } else { self.renewed = true }
        let rom = from.wrapping_sub(0x1000_0000) as usize;
        // La puce copie par blocs de 128 octets ; une adresse mal alignée raccourcit le premier.
        let (mut left, mut at, mut first, mut most) = (len as i32, 0u32, true, 128i32);
        while left > 0 {
            let odd = (to & 7) as i32;
            let row = 0x800 - (to & 0x7FF) as i32;
            let n = left.min((most - odd).min(row));
            let read = n + (n & 1);
            let put = if first && n < 127 - odd { n - odd } else { read - odd };
            for i in 0..put.max(0) as u32 {
                let k = at + i;
                let b = if from >= 0x1000_0000 { self.rom.get(rom + k as usize).copied().unwrap_or(0) }
                    else if from >= 0x800_0000 { if self.save.flash { self.flash.byte(&self.save, from - 0x800_0000, k) } else { self.save.byte(from - 0x800_0000 + k) } } else { 0xFF };
                if to < 0x80_0000 { self.ram.w8(to, b) }
                to += 1;
            }
            to = (to + 7) & 0xFF_FFF8;
            at += read as u32;
            left -= read;
            first = false;
            most = if row < 8 { 128 - odd } else { 128 };
        }
        self.pi[0] = to;
        self.pi[1] = from.wrapping_add(at);
        self.cart_time(from, len);
    }
    fn cart_write(&mut self, len: u32) {
        let (from, to) = (self.pi[0], self.pi[1]);
        if (0x800_0000..0x1000_0000).contains(&to) {
            for i in 0..len { let b = self.ram.r8(from + i); if self.save.flash { self.flash.page[(i & 127) as usize] = b } else { self.save.put(to - 0x800_0000 + i, b) } }
        }
        self.pi[0] = (from + len + 7) & 0xFF_FFF8;
        self.pi[1] = to.wrapping_add(len);
        self.cart_time(to, len);
    }
    /// La cartouche répond à la vitesse que le jeu a demandée, page par page.
    fn cart_time(&mut self, from: u32, len: u32) {
        self.pi_busy = true;
        let d = if matches!(from >> 24, 5 | 8..=15) { &self.pi[9..13] } else { &self.pi[5..9] };
        let (wait, pulse, shift, rest) = (d[0] as u64, d[1] as u64, (d[2] & 15) + 2, (d[3] & 3) as u64);
        let (len, page) = ((len | 1) + 1, 1 << shift);
        let last = from + len - 2;
        let pages = ((last >> shift) - (from >> shift) + 1) as u64;
        let (mut full, mut part) = (0, 0);
        if pages == 1 {
            if len == 128 { full = 1 } else { part = len }
        } else {
            if from & (page - 1) == 0 { full += 1 } else { part += page - (from & (page - 1)) }
            if (last + 2) & (page - 1) == 0 { full += 1 } else { part += (last & (page - 1)) + 2 }
            full += (pages as u32 - 2) * page / 128;
        }
        let ticks = (15 + wait) * pages + (pulse + rest + 2) * len as u64 / 2 + full as u64 * 28 + part as u64;
        self.after(Event::Cart, ticks * 3 / 2);
    }

    // --- Manettes ---

    fn serial(&mut self) { self.si_busy = true; self.after(Event::Serial, 12_000) }

    fn pif_command(&mut self) {
        let c = self.pif.ram[63];
        if c & 1 != 0 { self.pif.ask = true; self.pif.ram[63] &= !1 }
        if c & 2 != 0 { self.challenge(); self.pif.ram[63] &= !2 }
        if c & 0x30 != 0 { self.pif.ram[63] = 0x80 }
        if c & 8 != 0 { self.pif.ram[63] &= !8 }
    }
    /// Question piège de certaines cartouches, posée pour vérifier qu'elles sont d'origine.
    fn challenge(&mut self) {
        const T: [u8; 32] = [4, 7, 10, 7, 14, 5, 14, 1, 12, 15, 8, 15, 6, 3, 6, 9, 4, 1, 10, 7, 14, 5, 14, 1, 12, 9, 8, 5, 6, 3, 12, 9];
        let (mut key, mut sel) = (0xBu8, 0u8);
        for i in 0..30 {
            let (at, shift) = (48 + i / 2, if i & 1 == 0 { 4 } else { 0 });
            let data = key.wrapping_add(5 * (self.pif.ram[at] >> shift & 15)) & 15;
            self.pif.ram[at] = self.pif.ram[at] & !(15 << shift) | data << shift;
            key = T[(sel << 4 | data) as usize];
            let mut m = data >> 3;
            let mut mag = data & 7;
            if m != 0 { mag = !mag & 7 }
            if mag % 3 != 1 { m ^= 1 }
            if sel != 0 {
                if data == 1 || data == 9 { m = 1 }
                if data == 11 || data == 14 { m = 0 }
            }
            sel = m;
        }
    }

    fn ask(&mut self) {
        let mut m = self.pif.ram;
        let (mut i, mut who) = (0, 0);
        while i < 63 && who < 6 {
            let n = m[i];
            i += 1;
            match n {
                0xFE => break,
                0xFF => continue,
                0xFD | 0 => { who += 1; continue }
                _ => {}
            }
            let (send, at) = ((n & 63) as usize, i);
            let get = (m[at] & 63) as usize;
            let (a, b) = (at + 1, at + 1 + send);
            if b + get > 63 { break }
            m[at] &= 63;
            let q: Vec<u8> = m[a..b].to_vec();
            let mut r = vec![0u8; get.max(40)];
            let ok = if who < 4 { self.pad(who, &q, &mut r, get) } else if who == 4 { self.eeprom(&q, &mut r, get) } else { false };
            if ok { m[b..b + get].copy_from_slice(&r[..get]) } else { m[at] |= 0x80 }
            i = b + get;
            who += 1;
        }
        self.pif.ram = m;
    }

    fn pad(&mut self, who: usize, q: &[u8], r: &mut [u8], get: usize) -> bool {
        let Some(keys) = self.pif.pads[who] else { return false };
        let plug = self.pif.plug[who];
        let crc = |d: &[u8]| (0..33).fold(0u8, |mut c, i| { for j in (0..8).rev() { let x = if c & 0x80 != 0 { 0x85 } else { 0 }; c = c << 1 | if i < 32 { d[i] >> j & 1 } else { 0 }; c ^= x } c });
        match q.first() {
            Some(0 | 0xFF) => r[..3].copy_from_slice(&[5, 0, if plug == 0 { 2 } else { 1 }]),
            Some(1) => r[..4].copy_from_slice(&keys.to_be_bytes()),
            Some(2) if q.len() >= 3 => {
                let a = u16::from_be_bytes([q[1], q[2]]) as usize & !31;
                for i in 0..32 { r[i] = match plug { 1 => self.save.card.get(who * 0x8000 + a + i).copied().filter(|_| a < 0x8000).unwrap_or(0), 2 => if (0x8000..0x9000).contains(&a) { 0x80 } else { 0 }, _ => 0 } }
                r[32] = crc(&r[..32]) ^ if plug == 0 { 0xFF } else { 0 };
                let _ = get;
            }
            Some(3) if q.len() >= 35 => {
                let a = u16::from_be_bytes([q[1], q[2]]) as usize & !31;
                if plug == 1 && a < 0x8000 { let at = who * 0x8000 + a; self.save.card[at..at + 32].copy_from_slice(&q[3..35]); self.save.dirty = true }
                if plug == 2 && a >= 0xC000 { let on = q[3] & 1 != 0; self.pif.shaking[who] = on; self.pif.shook |= on && who == 0 }
                r[0] = crc(&q[3..35]) ^ if plug == 0 { 0xFF } else { 0 };
            }
            _ => return false,
        }
        true
    }
    fn eeprom(&mut self, q: &[u8], r: &mut [u8], get: usize) -> bool {
        let n = self.save.eeprom.len();
        if n == 0 { return false }
        match q.first() {
            Some(0 | 0xFF) => r[..3].copy_from_slice(&[0, if n > 512 { 0xC0 } else { 0x80 }, (self.save.busy as u8) << 7]),
            Some(4) if q.len() >= 2 => for i in 0..get.min(8) { r[i] = self.save.eeprom[(q[1] as usize * 8 + i) % n] },
            Some(5) if q.len() >= 10 => {
                for i in 0..8 { self.save.eeprom[(q[1] as usize * 8 + i) % n] = q[2 + i] }
                self.save.dirty = true;
                r[0] = 0;
            }
            _ => return false,
        }
        true
    }

    // --- Son ---

    fn sound_time(&self, len: u32) -> u64 { (len / 4) as u64 * CLOCK / self.snd.rate.max(1) as u64 }
    fn sound_left(&self) -> u32 {
        if self.snd.count == 0 { return 0 }
        let gone = ((self.now - self.snd.since) * self.snd.rate as u64 / CLOCK) as u32 * 4;
        self.snd.len[0].saturating_sub(gone) & !7
    }
    fn sound_start(&mut self, t: u64) {
        self.snd.since = t;
        let (a, n) = (self.snd.addr[0], self.snd.len[0]);
        if self.snd.on && self.snd.queue.len() < 40_000 {
            for i in 0..n / 2 { self.snd.queue.push_back(self.ram.r16((a + i * 2) & 0x7F_FFFF) as i16) }
        }
        let d = self.sound_time(n).max(200);
        self.at(Event::Sound, t + d);
    }
    fn sound_done(&mut self, t: u64) {
        self.snd.count = self.snd.count.saturating_sub(1);
        if self.snd.count > 0 {
            (self.snd.addr[0], self.snd.len[0]) = (self.snd.addr[1], self.snd.len[1]);
            self.sound_start(t);
            self.raise(AI);
        }
    }
    /// Ce qu'on entend pendant `n` pas de 1/44100 s. Le jeu choisit sa propre cadence.
    pub fn listen(&mut self, n: usize, out: &mut Vec<[f32; 2]>) {
        let s = &mut self.snd;
        let step = s.rate as f64 / 44100.0;
        // Trop d'avance : on rattrape sans que l'oreille s'en aperçoive.
        let step = if s.queue.len() > 9000 { step * 1.01 } else { step };
        for _ in 0..n {
            s.place += step;
            while s.place >= 1.0 {
                s.place -= 1.0;
                (s.last[0], s.last[1]) = (s.last[2], s.last[3]);
                match (s.queue.pop_front(), s.queue.pop_front()) {
                    (Some(l), Some(r)) => (s.last[2], s.last[3]) = (l, r),
                    _ => { s.last[2] = (s.last[2] as i32 * 63 / 64) as i16; s.last[3] = (s.last[3] as i32 * 63 / 64) as i16 }
                }
            }
            let k = s.place as f32;
            out.push([0, 1].map(|c| (s.last[c] as f32 * (1.0 - k) + s.last[c + 2] as f32 * k) / 32768.0));
        }
    }
}
