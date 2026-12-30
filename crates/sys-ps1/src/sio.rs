//! Liaison avec les manettes et les cartes mémoire.

use emu_core::persist;

pub const CARD: usize = 0x2_0000;

/// Boutons, un bit à 1 par bouton enfoncé, dans l'ordre de la console.
#[derive(Clone, Copy, Default)]
pub struct Buttons { pub keys: u16, pub sticks: [u8; 4] }

#[derive(Default)]
struct Joypad {
    plugged: bool,
    /// Manette à deux sticks ; `analog` suit le bouton du même nom.
    dual: bool,
    analog: bool,
    locked: bool,
    config: bool,
    keys: u16,
    sticks: [u8; 4],
    map: [u8; 6],
    motors: [u8; 2],
    /// Octets déjà échangés ; bit 6 : le jeu vient de demander le mode de réglage.
    step: u8,
    command: u8,
    reply: [u8; 6],
}
persist!(Joypad { plugged, dual, analog, locked, config, keys, sticks, map, motors, step, command, reply });

/// La manette a tout dit.
const OVER: u8 = 0x3F;

impl Joypad {
    fn id(&self) -> u8 {
        if self.config { 0xF3 } else if self.analog { 0x73 } else { 0x41 }
    }
    fn byte(&mut self, v: u8) -> (u8, bool) {
        let step = self.step & 0x3F;
        if step == OVER { return (0xFF, false) }
        self.step += 1;
        match step {
            0 => (0xFF, true),
            1 => {
                self.command = v;
                let k = !self.keys;
                let keys = [k as u8, (k >> 8) as u8];
                self.reply = match v {
                    0x42 => [keys[0], keys[1], self.sticks[0], self.sticks[1], self.sticks[2], self.sticks[3]],
                    0x43 if !self.config => [keys[0], keys[1], self.sticks[0], self.sticks[1], self.sticks[2], self.sticks[3]],
                    0x43 | 0x44 | 0x46 | 0x4C => [0; 6],
                    0x45 => [1, 2, self.analog as u8, 2, 1, 0],
                    0x47 => [0, 0, 2, 0, 1, 0],
                    0x4D => self.map,
                    _ => [0; 6],
                };
                let ok = v == 0x42 || self.dual && (v == 0x43 || self.config && matches!(v, 0x44..=0x47 | 0x4C | 0x4D));
                if ok { (self.id(), true) } else { self.step = OVER; (0xFF, false) }
            }
            2 => (0x5A, true),
            _ if step < 9 => {
                let i = step as usize - 3;
                let out = self.reply[i];
                let last = i + 1 == if self.id() == 0x41 { 2 } else { 6 };
                match self.command {
                    0x42 => match self.map[i] { 0 if self.dual => self.motors[0] = v & 1, 1 if self.dual => self.motors[1] = v, _ => {} },
                    0x44 if i == 0 => self.analog = v == 1,
                    0x44 if i == 1 => self.locked = v == 3,
                    0x46 if i == 0 => (self.reply[2], self.reply[3], self.reply[4], self.reply[5]) = match v { 0 => (1, 2, 0, 10), 1 => (1, 1, 1, 20), _ => (0, 0, 0, 0) },
                    0x4C if i == 0 => self.reply[3] = match v { 0 => 4, 1 => 7, _ => 0 },
                    0x4D => self.map[i] = v,
                    _ => {}
                }
                // Entrer ou sortir du mode de réglage ne compte qu'à la fin.
                if self.command == 0x43 && i == 0 { self.step |= (v & 1) << 6 }
                if last { self.step = self.step & 0x40 | OVER; return (out, false) }
                (out, true)
            }
            _ => (0xFF, false),
        }
    }
}

pub struct Card {
    pub data: Vec<u8>,
    pub dirty: bool,
    /// Bit 3 : personne ne l'a encore relue depuis son branchement.
    flag: u8,
    step: u16,
    command: u8,
    sector: u16,
    sum: u8,
    last: u8,
    good: bool,
    hold: Vec<u8>,
}
persist!(Card { data, flag, step, command, sector, sum, last, good, hold });

impl Default for Card {
    fn default() -> Self {
        Self { data: blank(), dirty: false, flag: 8, step: 0, command: 0, sector: 0, sum: 0, last: 0, good: false, hold: vec![0; 128] }
    }
}

/// Une carte neuve, déjà préparée comme le ferait la console.
pub fn blank() -> Vec<u8> {
    let mut d = vec![0; CARD];
    let seal = |f: &mut [u8]| f[127] = f[..127].iter().fold(0, |a, b| a ^ b);
    d[..2].copy_from_slice(b"MC");
    seal(&mut d[..128]);
    for i in 1..16 {
        let f = &mut d[i * 128..(i + 1) * 128];
        (f[0], f[8], f[9]) = (0xA0, 0xFF, 0xFF);
        seal(f);
    }
    for i in 16..36 {
        let f = &mut d[i * 128..(i + 1) * 128];
        (f[..4].fill(0xFF), f[8..10].fill(0xFF));
        seal(f);
    }
    let (a, b) = d.split_at_mut(63 * 128);
    b[..128].copy_from_slice(&a[..128]);
    d
}

impl Card {
    fn byte(&mut self, v: u8) -> (u8, bool) {
        let step = self.step;
        self.step = step.saturating_add(1);
        let before = std::mem::replace(&mut self.last, v);
        match step {
            0 => return (0xFF, true),
            1 => {
                self.command = v;
                return (self.flag, matches!(v, 0x52 | 0x53 | 0x57));
            }
            2 => return (0x5A, true),
            3 => return (0x5D, true),
            _ => {}
        }
        match self.command {
            0x53 => match step { 4 => (0x5C, true), 5 => (0x5D, true), 6 => (4, true), 7 | 8 => (0, true), 9 => (0x80, false), _ => (0xFF, false) },
            0x52 | 0x57 if step < 6 => {
                if step == 4 { self.sector = (v as u16) << 8; self.sum = v } else { self.sector |= v as u16; self.sum ^= v }
                (if step == 4 { 0 } else { before }, true)
            }
            0x52 => {
                let ok = self.sector < 0x400;
                match step {
                    6 => (0x5C, true),
                    7 => (0x5D, true),
                    8 => (if ok { (self.sector >> 8) as u8 } else { 0xFF }, true),
                    9 => (if ok { self.sector as u8 } else { 0xFF }, ok),
                    10..=137 => {
                        let d = self.data[self.sector as usize * 128 + step as usize - 10];
                        self.sum ^= d;
                        (d, true)
                    }
                    138 => (self.sum, true),
                    139 => (0x47, false),
                    _ => (0xFF, false),
                }
            }
            0x57 => match step {
                6..=133 => {
                    self.hold[step as usize - 6] = v;
                    self.sum ^= v;
                    (before, true)
                }
                134 => { self.good = self.sum == v; (before, true) }
                135 => (0x5C, true),
                136 => (0x5D, true),
                137 => {
                    if self.sector >= 0x400 { return (0xFF, false) }
                    if !self.good { return (0x4E, false) }
                    self.flag &= !8;
                    let at = self.sector as usize * 128;
                    if self.data[at..at + 128] != self.hold[..] {
                        self.data[at..at + 128].copy_from_slice(&self.hold);
                        self.dirty = true;
                    }
                    (0x47, false)
                }
                _ => (0xFF, false),
            },
            _ => (0xFF, false),
        }
    }
}

#[derive(Default)]
pub struct Sio {
    pub due: u64,
    pads: [Joypad; 2],
    pub card: Card,
    /// À qui l'on parle : 0 personne, 1 manette, 2 carte, 3 absent.
    who: u8,
    mode: u16,
    control: u16,
    baud: u16,
    tx: u16,
    rx: u8,
    has: bool,
    /// Un octet part ; puis l'appareil répond qu'il est prêt pour le suivant.
    sending: bool,
    ack: bool,
    ack_low: u64,
    irq: bool,
}
persist!(Sio { due, pads, card, who, mode, control, baud, tx, rx, has, sending, ack, ack_low, irq });

impl Sio {
    pub fn plug(&mut self, i: usize, plugged: bool, dual: bool) {
        let p = &mut self.pads[i];
        if p.dual != dual { (p.analog, p.config) = (false, false) }
        (p.plugged, p.dual) = (plugged, dual);
        if p.map == [0; 6] { p.map = [0xFF; 6] }
        if self.due == 0 { self.due = u64::MAX }
    }
    pub fn hold(&mut self, i: usize, b: Buttons) {
        (self.pads[i].keys, self.pads[i].sticks) = (b.keys, b.sticks);
    }
    /// Le bouton « Analog » de la manette.
    pub fn analog(&mut self, on: bool) {
        for p in &mut self.pads { if p.dual && !p.locked { p.analog = on } }
    }
    /// Vrai si le jeu a demandé les sticks de la première manette.
    pub fn sticks(&self) -> bool { self.pads[0].analog }
    pub fn shakes(&self) -> bool {
        self.pads[0].motors[0] != 0 || self.pads[0].motors[1] > 0x30
    }

    fn talk(&mut self, v: u8) -> (u8, bool) {
        let port = (self.control >> 13 & 1) as usize;
        if self.who == 0 {
            self.who = match v { 1 if self.pads[port].plugged => 1, 0x81 if port == 0 => 2, _ => 3 };
        }
        match self.who { 1 => self.pads[port].byte(v), 2 => self.card.byte(v), _ => (0xFF, false) }
    }
    fn hang_up(&mut self) {
        for p in &mut self.pads {
            if p.step & 0x40 != 0 && p.command == 0x43 && p.step & 0x3F > 3 { p.config = true }
            else if p.command == 0x43 && p.step & 0x3F > 3 { p.config = false }
            (p.step, p.command) = (0, 0);
        }
        (self.who, self.card.step) = (0, 0);
    }

    /// Vrai s'il faut une interruption.
    pub fn tick(&mut self, now: u64) -> bool {
        if now < self.due { return false }
        self.due = u64::MAX;
        if self.sending {
            self.sending = false;
            let (rx, ack) = self.talk(self.tx as u8);
            (self.rx, self.has) = (rx, true);
            if ack {
                self.ack = true;
                // La carte marque une longue pause le temps de trouver le bloc demandé.
                self.due = now + match self.who { 2 if self.card.command == 0x52 && self.card.step == 8 => 31_406, 2 => 406, _ => 338 };
            }
            return false;
        }
        if self.ack {
            self.ack = false;
            self.ack_low = now + 100;
            if self.control >> 12 & 1 != 0 && !self.irq {
                self.irq = true;
                return true;
            }
        }
        false
    }

    pub fn read(&mut self, r: u32, now: u64) -> u32 {
        match r {
            0..=3 => {
                let v = if self.has { self.rx } else { 0xFF };
                self.has = false;
                v as u32
            }
            4..=7 => (!self.sending) as u32 * 5 | (self.has as u32) << 1 | ((now < self.ack_low) as u32) << 7 | (self.irq as u32) << 9,
            8 | 9 => self.mode as u32,
            10 | 11 => self.control as u32,
            14 | 15 => self.baud as u32,
            0x14 => 5,
            _ => 0,
        }
    }

    pub fn write(&mut self, r: u32, v: u32, now: u64) {
        match r {
            0 => {
                if self.control & 3 != 3 { return }
                (self.tx, self.sending) = (v as u16, true);
                self.due = now + (self.baud.max(16) as u64) * 8;
            }
            8 => self.mode = v as u16,
            10 => {
                let v = v as u16;
                if v & 0x40 != 0 {
                    *self = Self { pads: std::mem::take(&mut self.pads), card: std::mem::take(&mut self.card), due: u64::MAX, ..Default::default() };
                    self.hang_up();
                    return;
                }
                if v & 0x10 != 0 { self.irq = false }
                if v & 2 == 0 || (v ^ self.control) >> 13 & 1 != 0 {
                    self.hang_up();
                    (self.ack, self.sending, self.due) = (false, false, u64::MAX);
                }
                self.control = v & !0x50;
            }
            14 => self.baud = v as u16,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(s: &mut Sio, list: &[u8]) -> Vec<u8> {
        s.write(10, 0x1003, 0);
        let mut now = 0;
        let out = list.iter().map(|b| {
            s.write(0, *b as u32, now);
            while s.due != u64::MAX { now = s.due; s.tick(now); }
            s.read(0, now) as u8
        }).collect();
        s.write(10, 0, now);
        out
    }

    #[test]
    fn a_game_may_ask_for_the_settings_twice() {
        let mut s = Sio::default();
        s.plug(0, true, true);
        assert_eq!(say(&mut s, &[1, 0x43, 0, 1, 0])[1], 0x41);
        assert_eq!(say(&mut s, &[1, 0x44, 0, 1, 0, 0, 0, 0, 0])[1], 0xF3);
        // Redemander alors qu'on y est déjà : la réponse reste entière.
        assert_eq!(say(&mut s, &[1, 0x43, 0, 1, 0, 0, 0, 0, 0]), [0xFF, 0xF3, 0x5A, 0, 0, 0, 0, 0, 0]);
        assert_eq!(say(&mut s, &[1, 0x43, 0, 0, 0, 0, 0, 0, 0])[1], 0xF3);
        assert_eq!(say(&mut s, &[1, 0x42, 0, 0, 0, 0, 0, 0, 0])[1], 0x73);
    }

    #[test]
    fn the_pad_answers_and_becomes_analog() {
        let mut s = Sio::default();
        s.plug(0, true, true);
        s.hold(0, Buttons { keys: 0x4008, sticks: [1, 2, 3, 4] });
        assert_eq!(say(&mut s, &[1, 0x42, 0, 0, 0]), [0xFF, 0x41, 0x5A, 0xF7, 0xBF]);
        say(&mut s, &[1, 0x43, 0, 1, 0]);
        assert_eq!(say(&mut s, &[1, 0x44, 0, 1, 3, 0, 0, 0, 0])[1], 0xF3);
        say(&mut s, &[1, 0x43, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(say(&mut s, &[1, 0x42, 0, 0, 0, 0, 0, 0, 0]), [0xFF, 0x73, 0x5A, 0xF7, 0xBF, 1, 2, 3, 4]);
    }

    #[test]
    fn the_card_keeps_what_is_written() {
        let mut s = Sio::default();
        s.plug(0, true, false);
        let mut w = vec![0x81, 0x57, 0, 0, 1, 2];
        w.extend([7; 128]);
        w.extend([3, 0, 0, 0]);
        assert_eq!(say(&mut s, &w).last(), Some(&0x47));
        let mut r = vec![0x81, 0x52, 0, 0, 1, 2];
        r.extend([0; 134]);
        let got = say(&mut s, &r);
        assert_eq!((&got[10..138], got[138], got[139]), (&[7; 128][..], 3, 0x47));
        assert!(s.card.dirty);
    }
}
