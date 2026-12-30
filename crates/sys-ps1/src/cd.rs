//! Lecteur de disques : ordres du jeu, déplacement de la tête, données et musique.

use crate::hw::CLOCK;
use disc::{Disc, SECTOR, bcd, msf};
use emu_core::persist;

/// Durée d'un secteur en vitesse simple.
const PERIOD: u64 = CLOCK / 75;
const NEVER: u64 = u64::MAX;

/// Réponses, numérotées comme la console les annonce.
const DATA: u8 = 1;
const DONE: u8 = 2;
const OK: u8 = 3;
const END: u8 = 4;
const ERROR: u8 = 5;

#[derive(Default, Clone, Copy)]
struct Reply { kind: u8, len: u8, bytes: [u8; 16] }
persist!(Reply { kind, len, bytes });

#[derive(Default, Clone, Copy)]
struct Xa { on: bool, file: u8, channel: u8, old: [[i32; 2]; 2] }
persist!(Xa { on, file, channel, old });

const RING: usize = 8192;

pub struct Cd {
    disc: std::cell::RefCell<Option<Disc>>,
    /// Région du disque : 0 Amérique, 1 Europe, 2 Japon.
    pub region: u8,
    pub due: u64,
    index: u8,
    mask: u8,
    flag: u8,
    line: bool,
    edge: bool,
    params: [u8; 16],
    count: usize,
    reply: Reply,
    read: usize,
    /// Réponses qui attendent que la précédente soit lue : accord, fin, données.
    wait: [Reply; 3],
    wait_at: u64,
    command: u8,
    command_at: u64,
    second: u8,
    second_at: u64,
    sector_at: u64,
    /// Ce que la tête fera en arrivant : 0 rien, 1 lire, 2 jouer.
    then: u8,
    seeking: bool,
    reading: bool,
    playing: bool,
    motor: bool,
    failed: bool,
    header: bool,
    muted: bool,
    mode: u8,
    want: i32,
    asked: bool,
    head: i32,
    count_read: u32,
    sector: Vec<u8>,
    /// Données offertes au jeu, et où il en est.
    data: Vec<u8>,
    at: usize,
    size: usize,
    fresh: usize,
    open: bool,
    offer: Vec<u8>,
    volume: [u8; 4],
    latch: [u8; 4],
    filter: [u8; 2],
    xa: Xa,
    /// Son du disque décodé d'avance.
    ring: Vec<[i16; 2]>,
    from: usize,
    held: usize,
    step: u32,
    phase: u32,
    song: usize,
}
persist!(Cd {
    due, index, mask, flag, line, edge, params, count, reply, read, wait, wait_at, command, command_at, second, second_at, sector_at, then, seeking, reading, playing, motor,
    failed, header, muted, mode, want, asked, head, count_read, sector, data, at, size, fresh, open, offer, volume, latch, filter, xa, ring, from, held, step, phase, song
});

impl Cd {
    pub fn new(mut disc: Option<Disc>) -> Self {
        let region = disc.as_mut().map_or(0, region);
        Self {
            region, due: NEVER, index: 0, mask: 0, flag: 0, line: false, edge: false, params: [0; 16], count: 0, reply: Reply::default(), read: 0,
            wait: Default::default(), wait_at: NEVER, command: 0, command_at: NEVER, second: 0, second_at: NEVER, sector_at: NEVER, then: 0, seeking: false, reading: false,
            playing: false, motor: disc.is_some(), failed: false, header: false, muted: false, mode: 0x20, want: 0, asked: false, head: 0, count_read: 0,
            sector: vec![0; SECTOR], data: vec![0; SECTOR], at: 0, size: 0, fresh: 0, open: false, offer: vec![0; SECTOR], volume: [0x80, 0, 0, 0x80], latch: [0x80, 0, 0, 0x80], filter: [0; 2], xa: Xa::default(),
            ring: vec![[0; 2]; RING], from: 0, held: 0, step: 1 << 16, phase: 0, song: 0, disc: disc.into(),
        }
    }
    /// Change de disque, comme si l'on ouvrait le capot.
    pub fn swap(&mut self, disc: Option<Disc>) {
        let old = std::mem::replace(self, Self::new(disc));
        (self.index, self.mask, self.volume, self.latch, self.due) = (old.index, old.mask, old.volume, old.latch, old.due);
        self.failed = true;
    }
    /// Reconnaît un disque parmi ceux d'un même jeu : ils n'ont jamais la même longueur.
    /// Un fichier du disque, pour le compagnon.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> { self.disc.borrow_mut().as_mut()?.file(path) }
    pub fn mark(&self) -> u32 { self.disc.borrow().as_ref().map_or(0, |d| d.end() as u32) }
    pub fn take_disc(&mut self) -> Option<Disc> { self.disc.get_mut().take() }

    fn period(&self) -> u64 { PERIOD >> (self.mode >> 7) }
    fn plan(&mut self) {
        self.due = self.command_at.min(self.second_at).min(self.sector_at).min(self.wait_at);
    }
    pub fn take_irq(&mut self) -> bool { std::mem::take(&mut self.edge) }
    fn signal(&mut self) {
        let on = self.flag & self.mask & 7 != 0;
        self.edge |= on && !self.line;
        self.line = on;
    }

    fn status(&self) -> u8 {
        (self.motor as u8) << 1 | (self.disc.borrow().is_none() as u8) << 4 | ((self.reading && !self.playing) as u8) << 5 | (self.seeking as u8) << 6 | (self.playing as u8) << 7
    }
    fn say(&mut self, kind: u8, bytes: &[u8]) {
        let mut r = Reply { kind, len: bytes.len() as u8, ..Default::default() };
        r.bytes[..bytes.len()].copy_from_slice(bytes);
        if self.flag != 0 {
            let slot = match kind { DATA => 2, DONE => 1, _ => 0 };
            self.wait[slot] = r;
        } else {
            self.deliver(r);
        }
    }
    fn deliver(&mut self, r: Reply) {
        (self.reply, self.read, self.flag) = (r, 0, r.kind);
        self.signal();
    }
    fn ok(&mut self) { self.say(OK, &[self.status()]) }
    fn error(&mut self, code: u8) { self.say(ERROR, &[self.status() | 1, code]) }

    // --- Registres ---

    pub fn read(&mut self, r: u32) -> u8 {
        match r & 3 {
            0 => {
                self.index | ((self.held > 0) as u8) << 2 | ((self.count == 0) as u8) << 3 | ((self.count < 16) as u8) << 4
                    | ((self.read < self.reply.len as usize) as u8) << 5 | (self.has_data() as u8) << 6 | ((self.command_at != NEVER) as u8) << 7
            }
            1 => {
                let v = self.reply.bytes[self.read & 15];
                self.read += 1;
                if self.read <= self.reply.len as usize { v } else { 0 }
            }
            2 => self.next_byte(),
            _ if self.index & 1 == 0 => self.mask | 0xE0,
            _ => self.flag | 0xE0,
        }
    }
    /// Présente au jeu le secteur le plus récent, s'il a ouvert le passage.
    fn fill(&mut self) {
        let from = if self.fresh == 2048 { 24 } else { 12 };
        self.data[..self.fresh].copy_from_slice(&self.offer[from..from + self.fresh]);
        (self.at, self.size) = (0, if self.open { self.fresh } else { 0 });
    }
    pub fn has_data(&self) -> bool { self.at < self.size }
    fn next_byte(&mut self) -> u8 {
        if !self.has_data() { return 0 }
        self.at += 1;
        self.data[self.at - 1]
    }
    pub fn read_word(&mut self) -> u32 {
        u32::from_le_bytes(std::array::from_fn(|_| self.next_byte()))
    }

    pub fn write(&mut self, r: u32, v: u8, now: u64) {
        match (r & 3, self.index) {
            (0, _) => self.index = v & 3,
            (1, 0) => {
                self.command = v;
                if self.command_at == NEVER { self.command_at = now + 25_000 }
            }
            (1, 3) => self.latch[3] = v,
            (2, 0) => if self.count < 16 { self.params[self.count] = v; self.count += 1 },
            (2, 1) => { self.mask = v & 31; self.signal() }
            (2, 2) => self.latch[0] = v,
            (2, 3) => self.latch[2] = v,
            (3, 0) => {
                self.open = v & 0x80 != 0;
                if !self.open || !self.has_data() { self.fill() }
            }
            (3, 1) => {
                if v & 0x40 != 0 { self.count = 0 }
                self.flag &= !(v & 7);
                self.signal();
                if self.flag == 0 && self.wait.iter().any(|w| w.kind != 0) && self.wait_at == NEVER { self.wait_at = now + 6_000 }
            }
            (3, 2) => self.latch[1] = v,
            (3, 3) => if v & 0x20 != 0 { self.volume = self.latch },
            _ => {}
        }
        self.plan();
    }

    // --- Déroulement ---

    pub fn tick(&mut self, now: u64) {
        if self.wait_at <= now {
            self.wait_at = NEVER;
            if self.flag == 0 && let Some(w) = self.wait.iter_mut().find(|w| w.kind != 0) {
                let r = std::mem::take(w);
                self.deliver(r);
            }
        }
        if self.command_at <= now {
            // Le contrôleur attend qu'on ait lu sa réponse précédente.
            if self.flag != 0 || self.wait_at != NEVER {
                self.command_at = now + 1_000;
            } else {
                self.command_at = NEVER;
                self.execute(self.command, now);
                self.count = 0;
            }
        }
        if self.second_at <= now {
            self.second_at = NEVER;
            self.finish(self.second);
        }
        if self.sector_at <= now {
            self.sector_at = NEVER;
            if self.seeking { self.arrive(now) } else if self.reading { self.next_sector(now) }
        }
        self.plan();
    }

    fn after(&mut self, c: u8, now: u64, wait: u64) {
        (self.second, self.second_at) = (c, now + wait);
    }
    fn stop(&mut self) {
        (self.reading, self.playing, self.seeking, self.then, self.sector_at) = (false, false, false, 0, NEVER);
        self.wait[2] = Reply::default();
    }
    fn seek(&mut self, now: u64, then: u8) {
        let far = (self.want - self.head).unsigned_abs() as u64;
        // Un petit saut dure quelques tours ; traverser le disque, un tiers de seconde.
        let mut time = self.period() * 3 + far * 45;
        if far > 1000 { time += CLOCK / 20 }
        if !self.motor { time += CLOCK / 2 }
        self.stop();
        (self.motor, self.seeking, self.then, self.asked) = (true, true, then, false);
        self.sector_at = now + time;
    }

    fn execute(&mut self, c: u8, now: u64) {
        let p = self.params;
        let need = match c { 0x02 => 3, 0x0D => 2, 0x0E | 0x12 | 0x14 => 1, 0x03 | 0x19 => self.count, _ => 0 };
        if self.count != need && c < 0x1F { return self.error(0x20) }
        let un = |v: u8| (v >> 4) as i32 * 10 + (v & 15) as i32;
        let bad = |v: u8| v & 15 > 9 || v > 0x99;
        if self.disc.borrow().is_none() && matches!(c, 0x03..=0x06 | 0x10..=0x16 | 0x1B | 0x1E) { return self.error(0x80) }
        match c {
            0x01 => { self.ok(); self.failed = false }
            0x02 => {
                if p[..3].iter().any(|v| bad(*v)) || p[1] > 0x59 || p[2] > 0x74 { return self.error(0x10) }
                self.want = (un(p[0]) * 60 + un(p[1])) * 75 + un(p[2]) - 150;
                self.asked = true;
                self.ok();
            }
            0x03 => {
                let n = if self.count > 0 { un(p[0]) as usize } else { 0 };
                if n > 0 {
                    let Some(t) = self.disc.borrow().as_ref().and_then(|d| d.tracks.get(n - 1).cloned()) else { return self.error(0x10) };
                    self.want = t.start;
                    self.asked = true;
                }
                self.ok();
                if !self.asked { self.want = self.head }
                (self.held, self.song) = (0, 0);
                if self.asked || !self.playing { self.seek(now, 2) }
            }
            0x04 | 0x05 => {
                if !self.playing { return self.error(0x80) }
                self.head = (self.head + if c == 4 { 600 } else { -600 }).max(0);
                self.ok();
            }
            0x06 | 0x1B => {
                self.ok();
                if !self.asked && (self.reading && !self.playing || self.then == 1) { return }
                if !self.asked { self.want = self.head }
                (self.xa, self.held, self.count_read) = (Xa::default(), 0, 0);
                self.seek(now, 1);
            }
            0x07 => if self.motor { self.error(0x20) } else { self.ok(); self.after(c, now, CLOCK) },
            0x08 => { self.stop(); self.ok(); self.after(c, now, if self.motor { CLOCK / 3 } else { 50_000 }) }
            0x09 => {
                if self.seeking && self.then != 0 && self.sector_at > now + self.period() { return self.error(0x80) }
                let busy = self.reading || self.playing;
                self.ok();
                self.stop();
                self.after(c, now, if busy { self.period() * 5 } else { 7_000 });
            }
            0x0A => {
                self.ok();
                self.stop();
                (self.mode, self.muted, self.motor, self.fresh, self.held) = (0x20, false, self.disc.borrow().is_some(), 0, 0);
                self.after(c, now, 4_000_000);
            }
            0x0B => { self.muted = true; self.ok() }
            0x0C => { self.muted = false; self.ok() }
            0x0D => { self.filter = [p[0], p[1]]; self.xa.on = false; self.ok() }
            0x0E => { self.mode = p[0]; self.ok() }
            0x0F => self.say(OK, &[self.status(), self.mode, 0, self.filter[0], self.filter[1]]),
            0x10 => {
                if self.seeking || !self.header { return self.error(0x80) }
                let h: [u8; 8] = std::array::from_fn(|i| self.sector[12 + i]);
                self.say(OK, &h);
            }
            0x11 => { let q = self.place(self.head - self.reading as i32); self.say(OK, &q) }
            0x12 => { if p[0] == 0 { return self.error(0x10) } self.ok(); self.after(if p[0] == 1 { c } else { 0x13 }, now, CLOCK) }
            0x13 => { let n = self.disc.borrow().as_ref().map_or(1, |d| d.tracks.len()); self.say(OK, &[self.status(), 1, bcd(n as i32)]) }
            0x14 => {
                let n = un(p[0]) as usize;
                let at = self.disc.borrow().as_ref().and_then(|d| if n == 0 { Some(d.end()) } else { d.tracks.get(n - 1).map(|t| t.start) });
                match at {
                    Some(at) if !bad(p[0]) => { let m = msf(at); self.say(OK, &[self.status(), m[0], m[1]]) }
                    _ => self.error(0x10),
                }
            }
            0x15 | 0x16 => { self.ok(); if !self.asked { self.want = self.head } self.seek(now, 0) }
            0x19 => match p[0] {
                0x20 => self.say(OK, &[0x95, 0x05, 0x16, 0xC1]),
                0x21 => self.say(OK, &[!self.motor as u8]),
                0x22 => self.say(OK, [&b"for U/C"[..], b"for Europe", b"for Japan"][self.region as usize]),
                4 => self.ok(),
                5 => self.say(OK, &[0, 0]),
                _ => self.error(0x10),
            },
            0x1A => { self.ok(); self.after(c, now, 33_000) }
            0x1C => { self.ok(); self.stop(); self.mode = 0x20 }
            0x1E => { self.ok(); self.after(c, now, CLOCK / 2) }
            _ => self.error(0x40),
        }
    }

    fn finish(&mut self, c: u8) {
        match c {
            0x07 => self.motor = true,
            0x08 => (self.motor, self.head, self.header) = (false, 0, false),
            0x13 => return self.error(0x40),
            0x1A => {
                let Some(data) = self.disc.borrow().as_ref().map(|d| d.tracks[0].data) else { return self.say(ERROR, &[8, 0x40, 0, 0, 0, 0, 0, 0]) };
                if !data { return self.say(ERROR, &[0x0A, 0x90, 0, 0, 0, 0, 0, 0]) }
                let s = self.status();
                return self.say(DONE, &[s, 0, 0x20, 0, b'S', b'C', b'E', b"AEI"[self.region as usize]]);
            }
            _ => {}
        }
        self.say(DONE, &[self.status()]);
    }

    fn arrive(&mut self, now: u64) {
        self.seeking = false;
        let then = std::mem::take(&mut self.then);
        let track = self.disc.borrow().as_ref().and_then(|d| Some((d.track(self.want)?, d.tracks[d.track(self.want)?].data)));
        if self.want < 0 || track.is_none() || then == 1 && !track.is_some_and(|t| t.1) && self.mode & 1 == 0 {
            self.motor = true;
            return self.say(ERROR, &[self.status() | 5, 4]);
        }
        self.head = self.want;
        match then {
            0 => {
                self.load(self.want);
                self.say(DONE, &[self.status()]);
            }
            1 => { self.reading = true; self.sector_at = now + self.period() }
            _ => {
                (self.reading, self.playing) = (true, true);
                self.song = track.map_or(0, |t| t.0);
                self.sector_at = now + 1;
            }
        }
    }
    fn load(&mut self, lba: i32) -> bool {
        let Some(d) = self.disc.get_mut() else { return false };
        let s: &mut disc::Sector = (&mut self.sector[..]).try_into().unwrap();
        let ok = d.read(lba, s);
        self.header = d.track(lba).is_some_and(|t| d.tracks[t].data);
        ok
    }
    /// Où se trouve la tête : piste, repère, temps dans la piste, temps sur le disque.
    fn place(&self, lba: i32) -> [u8; 8] {
        let held = self.disc.borrow();
        let Some(d) = held.as_ref() else { return [0; 8] };
        let i = d.track(lba).unwrap_or(d.tracks.len() - 1);
        let t = &d.tracks[i];
        let [a, b, c] = msf((lba - t.start).abs() - 150);
        let [x, y, z] = msf(lba.max(-150));
        [bcd(i as i32 + 1), (lba >= t.start) as u8, a, b, c, x, y, z]
    }

    fn next_sector(&mut self, now: u64) {
        let lba = self.head;
        if !self.load(lba) {
            self.stop();
            return self.say(END, &[self.status()]);
        }
        self.sector_at = now + if self.playing { PERIOD } else { self.period() };
        self.head += 1;
        self.count_read += 1;
        if self.playing { return self.play(lba) }
        let (sub, audio) = (self.sector[18], self.sector[15] == 2 && self.sector[18] & 0x44 == 0x44);
        if audio && self.mode & 8 != 0 && self.sector[16..18] != self.filter { return }
        if audio && self.mode & 0x40 != 0 { return self.voice(sub) }
        if audio && self.mode & 8 != 0 { return }
        self.offer.copy_from_slice(&self.sector);
        self.fresh = if self.mode & 0x20 != 0 { 2340 } else { 2048 };
        self.fill();
        self.say(DATA, &[self.status()]);
    }

    fn play(&mut self, lba: i32) {
        let track = self.disc.borrow().as_ref().and_then(|d| d.track(lba)).unwrap_or(0);
        if self.mode & 2 != 0 && track != self.song {
            self.stop();
            return self.say(END, &[self.status()]);
        }
        if !self.header {
            self.step = 1 << 16;
            for i in 0..588 {
                let s = &self.sector[i * 4..i * 4 + 4];
                self.push([i16::from_le_bytes([s[0], s[1]]), i16::from_le_bytes([s[2], s[3]])]);
            }
        }
        if self.mode & 4 != 0 {
            let q = self.place(lba);
            // Un compte rendu tous les dixièmes de tour : tantôt la piste, tantôt le disque.
            if q[7] & 15 == 0 {
                let t = if q[7] >> 4 & 1 == 0 { [q[5], q[6], q[7]] } else { [q[2], q[3] | 0x80, q[4]] };
                self.say(DATA, &[self.status(), q[0], q[1], t[0], t[1], t[2], 0, 0]);
            }
        }
    }

    // --- Son ---

    fn push(&mut self, s: [i16; 2]) {
        if self.held < RING - 8 {
            self.ring[(self.from + self.held) % RING] = s;
            self.held += 1;
        }
    }

    /// Un secteur de son comprimé, mêlé aux données.
    fn voice(&mut self, sub: u8) {
        let (file, channel) = (self.sector[16], self.sector[17]);
        if !self.xa.on {
            if channel == 0xFF && self.mode & 8 == 0 { return }
            (self.xa.on, self.xa.file, self.xa.channel) = (true, file, channel);
        } else if (self.xa.file, self.xa.channel) != (file, channel) {
            return;
        }
        if sub & 0x80 != 0 { self.xa.on = false }
        let info = self.sector[19];
        let (stereo, wide) = (info & 1 != 0, info & 0x10 != 0);
        self.step = ((if info & 4 != 0 { 18_900u64 } else { 37_800 } << 16) / 44_100) as u32;
        static UP: [i32; 4] = [0, 60, 115, 98];
        static DOWN: [i32; 4] = [0, 0, -52, -55];
        let units = if wide { 4 } else { 8 };
        for group in 0..18 {
            let base = 24 + group * 128;
            let mut out = [[0i16; 28]; 8];
            for (u, out) in out.iter_mut().enumerate().take(units) {
                let head = self.sector[base + 4 + u];
                let (shift, f) = (if head & 15 > 12 { 9 } else { head & 15 }, (head >> 4 & 3) as usize);
                let old = &mut self.xa.old[if stereo { u & 1 } else { 0 }];
                for (w, out) in out.iter_mut().enumerate() {
                    let at = base + 16 + w * 4;
                    let raw = if wide { (self.sector[at + u] as u16) << 8 } else { ((self.sector[at + u / 2] >> ((u & 1) * 4) & 15) as u16) << 12 };
                    let s = ((raw as i16 as i32 >> shift) + (old[0] * UP[f] + old[1] * DOWN[f] + 32) / 64).clamp(-0x8000, 0x7FFF);
                    *old = [s, old[0]];
                    *out = s as i16;
                }
            }
            if stereo {
                for p in out.chunks(2).take(units / 2) { for (l, r) in p[0].iter().zip(p[1]) { self.push([*l, r]) } }
            } else {
                for o in out.iter().take(units) { for s in o { self.push([*s; 2]) } }
            }
        }
    }

    /// Échantillon suivant, à 44100 par seconde.
    pub fn sample(&mut self) -> [i32; 2] {
        if self.held < 4 {
            // Fin du son : on laisse filer les derniers.
            if !self.reading && self.held > 0 { self.held = 0 }
            return [0; 2];
        }
        let s: [f32; 2] = std::array::from_fn(|c| {
            let p = |i: usize| self.ring[(self.from + i) % RING][c] as f32;
            if self.phase == 0 { return p(1) }
            // Courbe qui passe par les quatre points voisins.
            let (t, a, b, d, e) = (self.phase as f32 / 65536.0, p(0), p(1), p(2), p(3));
            b + 0.5 * t * (d - a + t * (2.0 * a - 5.0 * b + 4.0 * d - e + t * (3.0 * (b - d) + e - a)))
        });
        self.phase += self.step;
        let n = (self.phase >> 16) as usize;
        self.phase &= 0xFFFF;
        (self.from, self.held) = ((self.from + n) % RING, self.held - n);
        if self.muted { return [0; 2] }
        let v = self.volume.map(|v| v as i32);
        let s = s.map(|s| s as i32);
        [(s[0] * v[0] >> 7) + (s[1] * v[2] >> 7), (s[0] * v[1] >> 7) + (s[1] * v[3] >> 7)].map(|s| s.clamp(-0x8000, 0x7FFF))
    }
}

/// Lit dans le disque pour quel pays il a été fait.
fn region(d: &mut Disc) -> u8 {
    let mut s = [0; SECTOR];
    d.read(4, &mut s);
    let text = String::from_utf8_lossy(&s[24..200]);
    if text.contains("Euro") { 1 } else if text.contains("Inc.") { 2 } else { 0 }
}
