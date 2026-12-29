//! Ports des manettes à 3 et 6 boutons, et prises à quatre joueurs.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::{Button, Pad, persist};

/// Sans nouvelle bascule, la manette à 6 boutons repart du début après 1,6 ms.
const TIMEOUT: u64 = 85_909;

#[derive(Default)]
pub struct Port {
    /// Broches pilotées par la console.
    pub control: u8,
    latch: u8,
    lines: u8,
    select: bool,
    counter: u8,
    last: u64,
    /// Haut, bas, gauche, droite, A, B, C, X, Y, Z, Start, Mode ; 1 : appuyé.
    buttons: u16,
    pub six: bool,
}
persist!(Port { control, latch, lines, select, counter, last, buttons });

impl Port {
    pub fn reset(&mut self) {
        (self.control, self.latch, self.lines) = (0, 0x7F, 0x7F);
        (self.select, self.counter) = (true, 0);
    }

    pub fn set_pad(&mut self, pad: Pad, swap: bool) {
        use Button::*;
        let mut order = [Up, Down, Left, Right, A, B, C, X, Y, Z, Start, Select];
        if swap {
            order.swap(4, 6);
        }
        self.buttons = order.iter().enumerate().fold(0, |v, (i, b)| v | (pad.pressed(*b) as u16) << i);
        // Une vraie croix ne permet pas deux directions opposées.
        for pair in [3, 12] {
            if self.buttons & pair == pair {
                self.buttons &= !pair;
            }
        }
    }

    fn pressed(&self) -> u8 {
        let b = self.buttons;
        let bit = |i: u16, to: u8| ((b >> i & 1) as u8) << to;
        let cross = (b & 15) as u8;
        let phase = if self.six { self.counter } else { 0 };
        if !self.select {
            let low = match phase { 2 => 15, 3 => 0, _ => cross & 3 | 12 };
            low | bit(4, 4) | bit(10, 5)
        } else {
            let low = if phase == 3 { bit(9, 0) | bit(8, 1) | bit(7, 2) | bit(11, 3) } else { cross };
            low | bit(5, 4) | bit(6, 5)
        }
    }

    fn update(&mut self, now: u64) {
        if now.wrapping_sub(self.last) > TIMEOUT {
            self.counter = 0;
        }
        let out = 0x80 | self.control;
        let v = !self.pressed() & 0x3F | self.lines & 0xC0;
        self.lines = self.latch & out | v & !out;
        let select = self.lines & 0x40 != 0;
        if select && !self.select {
            self.counter = (self.counter + 1).min(4);
            self.last = now;
        }
        self.select = select;
    }

    pub fn read(&mut self, now: u64) -> u8 {
        self.update(now);
        self.lines
    }
    pub fn write(&mut self, v: u8, now: u64) {
        self.latch = v;
        self.update(now);
    }
    pub fn set_control(&mut self, v: u8, now: u64) {
        self.control = v;
        self.update(now);
    }
}

/// Prise pour quatre manettes, à la place des deux ports. Rien n'est gardé dans les
/// sauvegardes d'état : les jeux reprennent le dialogue à chaque image, et le sens des
/// broches est recopié des vrais ports.
#[derive(Default)]
pub struct Tap {
    pub kind: TapKind,
    /// Port de la Team Player.
    pub on: usize,
    pub pads: [Port; 4],
    /// Team Player : rang du quartet présenté, et dernières lignes TH et TR vues.
    step: usize,
    lines: u8,
    latch: u8,
    /// 4 Way Play : manette choisie par le deuxième port.
    current: u8,
    control: [u8; 2],
}
#[derive(Default, Clone, Copy, PartialEq)]
pub enum TapKind { #[default] None, TeamPlayer, FourWay }
impl TapKind {
    /// La prise tient-elle ce port ? La Team Player n'en occupe qu'un, l'autre garde sa manette.
    pub fn holds(self, port: usize, on: usize) -> bool {
        match self { TapKind::None => false, TapKind::TeamPlayer => port == on, TapKind::FourWay => port < 2 }
    }
}

impl Tap {
    /// Les quartets annoncés après l'en-tête : types des manettes, puis leurs boutons, à l'envers.
    fn nibble(&self, i: usize) -> u8 {
        if i < 4 {
            return self.pads[i].six as u8;
        }
        let mut i = i - 4;
        for p in &self.pads {
            let n = if p.six { 3 } else { 2 };
            if i < n {
                let b = |i: u16, to: u8| ((p.buttons >> i & 1) as u8) << to;
                return !match i {
                    0 => (p.buttons & 15) as u8,
                    1 => b(5, 0) | b(6, 1) | b(4, 2) | b(10, 3),
                    _ => b(9, 0) | b(8, 1) | b(7, 2) | b(11, 3),
                } & 15;
            }
            i -= n;
        }
        15
    }
    pub fn read(&mut self, port: usize, now: u64) -> u8 {
        match (self.kind, port) {
            (TapKind::TeamPlayer, _) => {
                let (th, tr) = (self.lines & 0x40, self.lines & 0x20);
                // TL recopie TR : la prise a suivi.
                let low = match self.step { _ if th != 0 => 3, 0 => 15, 1 | 2 => 0, n => self.nibble(n - 3) };
                th | tr | tr >> 1 | low
            }
            (TapKind::FourWay, 0) if self.current & 4 != 0 => 0x70,
            (TapKind::FourWay, 0) => self.pads[self.current as usize & 3].read(now),
            _ => 0x7F,
        }
    }
    fn shift(&mut self) {
        // Une broche que la console ne pilote pas reste haute.
        let v = (self.latch | !self.control[self.on]) & 0x60;
        if v & 0x40 != 0 {
            self.step = 0;
        } else if (v ^ self.lines) & 0x20 != 0 {
            self.step += 1;
        }
        self.lines = v;
    }
    pub fn write(&mut self, port: usize, v: u8, now: u64) {
        match (self.kind, port) {
            (TapKind::TeamPlayer, _) => {
                self.latch = v;
                self.shift();
            }
            (TapKind::FourWay, 0) => self.pads.iter_mut().for_each(|p| p.write(v, now)),
            (TapKind::FourWay, 1) => self.current = v >> 4 & 7,
            _ => {}
        }
    }
    pub fn set_control(&mut self, port: usize, v: u8, now: u64) {
        self.control[port] = v;
        if self.kind == TapKind::TeamPlayer {
            self.shift();
        } else if port == 0 {
            self.pads.iter_mut().for_each(|p| p.set_control(v, now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_buttons_answer_on_the_fourth_pulse() {
        let mut pad = Pad::default();
        [Button::Up, Button::X, Button::Start].iter().for_each(|b| pad.set(*b, true));
        for six in [false, true] {
            let mut p = Port { six, ..Port::default() };
            p.reset();
            p.set_pad(pad, false);
            p.set_control(0x40, 0);
            p.write(0x40, 0);
            let mut seen = vec![];
            for i in 0..4 {
                p.write(0, i);
                seen.push(p.read(i) & 0x3F);
                p.write(0x40, i);
                seen.push(p.read(i) & 0x3F);
            }
            let (low, high) = (0x12, 0x3E);
            let third = if six { [0x10, 0x3B] } else { [low, high] };
            assert_eq!(seen[..2], [low, high]);
            assert_eq!([seen[4], seen[5]], third, "{six} {seen:X?}");
        }
    }

    #[test]
    fn team_player_lists_every_pad() {
        let mut t = Tap { kind: TapKind::TeamPlayer, ..Tap::default() };
        t.pads[2].six = true;
        let mut pad = Pad::default();
        [Button::Down, Button::Start, Button::Z].iter().for_each(|b| pad.set(*b, true));
        t.pads[2].set_pad(pad, false);
        t.set_control(0, 0x60, 0);
        t.write(0, 0x60, 0);
        assert_eq!(t.read(0, 0) & 15, 3);
        t.write(0, 0x20, 0);
        let mut seen = vec![t.read(0, 0) & 15];
        for i in 0..15 {
            let tr = if i % 2 == 0 { 0 } else { 0x20 };
            t.write(0, tr, 0);
            let v = t.read(0, 0);
            assert_eq!(v & 0x10, tr >> 1, "la prise doit suivre");
            seen.push(v & 15);
        }
        assert_eq!(seen, [15, 0, 0, 0, 0, 1, 0, 15, 15, 15, 15, 13, 7, 14, 15, 15]);
    }
}
