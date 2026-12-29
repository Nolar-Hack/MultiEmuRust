//! Ports des manettes à 3 et 6 boutons.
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
}
