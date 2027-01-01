//! EEPROM série I²C des familles X24C01 et M24Cxx, reliée par deux fils.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use crate::persist;

const STANDBY: u8 = 0;
const DEVICE: u8 = 1;
const BANK: u8 = 2;
const ADDRESS: u8 = 3;
const READ: u8 = 4;
const WRITE: u8 = 5;

#[derive(Default)]
pub struct I2c {
    /// La plus ancienne puce n'a pas d'octet de sélection.
    old: bool,
    /// Deux octets d'adresse : à partir de 4 Kio.
    wide: bool,
    clock: bool,
    data: bool,
    mode: u8,
    counter: u8,
    device: u8,
    bank: u8,
    address: u8,
    input: u8,
    output: u8,
    /// 0 : acquittement.
    response: bool,
    page: [u8; 4],
    pending: u8,
}
persist!(I2c { clock, data, mode, counter, device, bank, address, input, output, response, page, pending });

impl I2c {
    pub fn new(size: usize) -> Self {
        Self { old: size == 128, wide: size >= 4096, clock: true, data: true, device: 0xA0, ..Self::default() }
    }

    pub fn read(&self) -> bool {
        if self.mode == STANDBY { self.data } else { self.response }
    }

    /// Nouveaux niveaux des fils, `None` pour un fil inchangé. Vrai si `mem` a changé.
    pub fn write(&mut self, clock: Option<bool>, data: Option<bool>, mem: &mut [u8]) -> bool {
        let (c0, d0) = (self.clock, self.data);
        self.clock = clock.unwrap_or(c0);
        self.data = data.unwrap_or(d0);
        let phase = self.mode;
        let mut dirty = false;
        if c0 && self.clock {
            if d0 && !self.data {
                (self.pending, self.counter) = (0, 0);
                self.mode = if self.old { ADDRESS } else { DEVICE };
            } else if !d0 && self.data {
                if self.old {
                    // La page mise de côté s'écrit à l'arrêt.
                    for i in (0..4).filter(|i| self.pending >> i & 1 != 0) {
                        mem[self.offset() & 0x7C | i] = self.page[i];
                        dirty = true;
                    }
                    self.pending = 0;
                }
                (self.counter, self.mode) = (0, STANDBY);
            }
        }
        if c0 && !self.clock {
            self.counter = if self.counter > 8 { 1 } else { self.counter + 1 };
        }
        if c0 || !self.clock {
            return dirty;
        }
        let bits = self.counter <= 8;
        let d = self.data as u8;
        match phase {
            DEVICE if bits => self.device = self.device << 1 | d,
            DEVICE if self.device >> 4 != 0xA => self.mode = STANDBY,
            DEVICE if self.device & 1 != 0 => self.fetch(mem),
            DEVICE => (self.mode, self.response) = (if self.wide { BANK } else { ADDRESS }, false),
            BANK if bits => self.bank = self.bank << 1 | d,
            BANK => (self.mode, self.response) = (ADDRESS, false),
            ADDRESS if bits => self.address = self.address << 1 | d,
            ADDRESS if self.old && self.address & 1 != 0 => self.fetch(mem),
            ADDRESS => (self.mode, self.response) = (WRITE, false),
            READ if bits => self.response = self.output >> (8 - self.counter) & 1 != 0,
            READ if d == 0 => {
                self.next(if self.old { 2 } else { 1 });
                self.fetch(mem);
            }
            READ => self.mode = STANDBY,
            WRITE if bits => self.input = self.input << 1 | d,
            WRITE => {
                self.response = false;
                let at = self.offset();
                if self.old {
                    self.page[at & 3] = self.input;
                    self.pending |= 1 << (at & 3);
                    self.address = self.address & !6 | self.address.wrapping_add(2) & 6;
                } else if !mem.is_empty() {
                    mem[at & (mem.len() - 1)] = self.input;
                    dirty = true;
                    self.next(1);
                }
            }
            _ => {}
        }
        dirty
    }

    fn next(&mut self, n: u8) {
        self.address = self.address.wrapping_add(n);
        if self.address == 0 {
            self.bank = self.bank.wrapping_add(1);
        }
    }
    fn fetch(&mut self, mem: &[u8]) {
        // Cartouche sans puce : rien ne répond.
        self.output = mem.get(self.offset() & mem.len().wrapping_sub(1)).copied().unwrap_or(0xFF);
        (self.mode, self.response) = (READ, false);
    }
    fn offset(&self) -> usize {
        let (d, b, a) = (self.device as usize >> 1, self.bank as usize, self.address as usize);
        if self.old { a >> 1 } else if self.wide { d << 16 | b << 8 | a } else { d << 8 | a }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn byte(e: &mut I2c, m: &mut [u8], v: u8) -> bool {
        for i in (0..8).rev() {
            e.write(Some(false), None, m);
            e.write(None, Some(v >> i & 1 != 0), m);
            e.write(Some(true), None, m);
        }
        e.write(Some(false), None, m);
        e.write(None, Some(true), m);
        e.write(Some(true), None, m);
        !e.read()
    }
    fn start(e: &mut I2c, m: &mut [u8]) {
        e.write(Some(false), None, m);
        e.write(None, Some(true), m);
        e.write(Some(true), None, m);
        e.write(None, Some(false), m);
    }
    fn stop(e: &mut I2c, m: &mut [u8]) {
        e.write(Some(false), None, m);
        e.write(None, Some(false), m);
        e.write(Some(true), None, m);
        e.write(None, Some(true), m);
    }

    #[test]
    fn a_byte_written_is_read_back() {
        for size in [128usize, 256, 2048, 8192] {
            let (mut e, mut m) = (I2c::new(size), vec![0xFF; size]);
            let head: &[u8] = match size { 128 => &[5 << 1], 8192 => &[0xA0, 0, 5], _ => &[0xA0, 5] };
            start(&mut e, &mut m);
            assert!(head.iter().chain(&[0x5A]).all(|b| byte(&mut e, &mut m, *b)));
            stop(&mut e, &mut m);
            assert_eq!(m[5], 0x5A, "{size}");
            start(&mut e, &mut m);
            if size == 128 {
                byte(&mut e, &mut m, 5 << 1 | 1);
            } else {
                head.iter().for_each(|b| { byte(&mut e, &mut m, *b); });
                start(&mut e, &mut m);
                byte(&mut e, &mut m, 0xA1);
            }
            let mut v = 0;
            for _ in 0..8 {
                e.write(Some(false), None, &mut m);
                e.write(Some(true), None, &mut m);
                v = v << 1 | e.read() as u8;
            }
            assert_eq!(v, 0x5A, "{size}");
        }
    }
}
