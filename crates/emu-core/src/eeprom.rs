//! EEPROM série de la famille 93C46 (mots de 16 bits), utilisée par des
//! cartouches de plusieurs consoles.

use crate::persist;

pub const DI: u8 = 1;
pub const CLK: u8 = 2;
pub const CS: u8 = 4;

pub struct Eeprom {
    lines: u8,
    /// Bits reçus depuis la sélection, précédés d'un 1 qui les compte.
    shift: u32,
    out: u32,
    out_bits: u8,
    data_out: bool,
    writable: bool,
    /// Bits d'adresse envoyés : 6 pour une 93C46, 8 pour une 93C56 ou 93C66.
    width: u32,
}
persist!(Eeprom { lines, shift, out, out_bits, data_out, writable });

impl Eeprom {
    pub fn new(width: u32) -> Self {
        Self { lines: 0, shift: 0, out: 0, out_bits: 0, data_out: true, writable: false, width }
    }
    /// Niveaux imposés par la console.
    pub fn lines(&self) -> u8 {
        self.lines
    }
    pub fn data_out(&self) -> bool {
        self.data_out
    }

    /// Change les lignes. Vrai si `mem`, dont la taille est une puissance de deux, a changé.
    pub fn write(&mut self, v: u8, mem: &mut [u8]) -> bool {
        let rise = v & CLK != 0 && self.lines & CLK == 0;
        self.lines = v;
        if v & CS == 0 {
            (self.shift, self.out_bits, self.data_out) = (0, 0, true);
            return false;
        }
        if !rise {
            return false;
        }
        if self.out_bits > 0 {
            self.out_bits -= 1;
            self.data_out = self.out >> self.out_bits & 1 != 0;
            return false;
        }
        let di = (v & DI) as u32;
        // Le premier 1 reçu est le bit de départ.
        if self.shift == 0 && di == 0 {
            return false;
        }
        self.shift = self.shift << 1 | di;
        let (bits, w) = (31 - self.shift.leading_zeros(), self.width);
        let cmd = w + 2;
        if bits < cmd {
            return false;
        }
        let words = mem.len() / 2;
        let (op, addr) = (self.shift >> (bits - 2) & 3, self.shift >> (bits - cmd) & ((1 << w) - 1));
        let mut set = |a: usize, v: u16| mem[a % words * 2..][..2].copy_from_slice(&v.to_le_bytes());
        let (at, special, data) = (addr as usize, addr >> (w - 2), self.shift as u16);
        let done = match (op, special, bits - cmd) {
            (2, _, 0) => {
                let a = at % words * 2;
                (self.out, self.out_bits, self.data_out) = (u16::from_le_bytes([mem[a], mem[a + 1]]) as u32, 16, false);
                self.shift = 0;
                return false;
            }
            (3, _, 0) => { if self.writable { set(at, 0xFFFF) } true }
            (0, 2, 0) => { if self.writable { (0..words).for_each(|a| set(a, 0xFFFF)) } true }
            (0, 0 | 3, 0) => {
                self.writable = special == 3;
                self.shift = 0;
                return false;
            }
            (1, _, 16) => { if self.writable { set(at, data) } true }
            (0, 1, 16) => { if self.writable { (0..words).for_each(|a| set(a, data)) } true }
            _ => false,
        };
        if done {
            self.shift = 0;
            self.data_out = true;
        }
        done && self.writable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_when_enabled_then_reads_back() {
        let (mut e, mut m) = (Eeprom::new(6), vec![0xFF; 128]);
        let mut send = |e: &mut Eeprom, bits: &str| {
            for b in bits.bytes() {
                let d = CS | (b - b'0');
                e.write(d, &mut m);
                e.write(d | CLK, &mut m);
            }
        };
        let word = "1010010100001111";
        for (enable, want) in [(false, 0xFFFF), (true, 0xA50F)] {
            if enable {
                send(&mut e, "100110000");
                e.write(0, &mut []);
            }
            send(&mut e, &format!("101000011{word}"));
            e.write(0, &mut []);
            send(&mut e, "110000011");
            assert!(!e.data_out(), "bit de tête");
            let mut got = 0u16;
            for _ in 0..16 {
                send(&mut e, "0");
                got = got << 1 | e.data_out() as u16;
            }
            assert_eq!(got, want);
            e.write(0, &mut []);
        }
    }
}
