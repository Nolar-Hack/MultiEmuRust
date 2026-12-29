//! Lecteur de disquettes Famicom Disk System.
//!
//! Adapté en Rust d'ares (voir `THIRD-PARTY.md`).

use emu_core::persist;

/// Taille d'une face dans un fichier `.fds`, et une fois les intervalles de la vraie disquette remis.
const FILE_SIDE: usize = 65500;
pub const SIDE: usize = 0x1_2000;

/// Contrôle de 16 bits qui suit chaque bloc.
fn crc(mut c: u16, v: u8) -> u16 {
    for i in 0..8 {
        let carry = c & 1 != 0;
        c = c >> 1 | (v as u16 >> i & 1) << 15;
        if carry {
            c ^= 0x8408;
        }
    }
    c
}

/// Une face telle que la tête la voit : silences, marques, blocs et contrôles.
fn expand(side: &[u8]) -> Vec<u8> {
    let mut out = vec![0; 28300 / 8];
    let mut at = 0;
    let mut size = 0;
    while at < side.len() {
        let length = match side[at] {
            1 => 56,
            2 => 2,
            3 => {
                size = side.get(at + 13..at + 15).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]) as usize);
                16
            }
            4 => 1 + size,
            _ => break,
        };
        let block = &side[at..(at + length).min(side.len())];
        out.push(0x80);
        out.extend(block);
        let c = [0x80].iter().chain(block).chain(&[0, 0]).fold(0, |c, b| crc(c, *b));
        out.extend(c.to_le_bytes());
        out.extend([0; 976 / 8]);
        at += length;
    }
    out.resize(SIDE.max(out.len()), 0);
    out
}

pub fn sides(file: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let body = file.strip_prefix(b"FDS\x1A").map_or(file, |_| &file[16.min(file.len())..]);
    if body.len() < 56 || &body[1..15] != b"*NINTENDO-HVC*" {
        return Err("ce fichier n'est pas une disquette Famicom".into());
    }
    Ok(body.chunks(FILE_SIDE).filter(|c| c.len() >= 56).map(expand).collect())
}

#[derive(Default)]
pub struct Fds {
    pub sides: Vec<Vec<u8>>,
    pub inserted: u8,
    pub irq: bool,
    pub dirty: bool,
    /// Le jeu demande si une disquette est là, sans rien lire.
    pub polled: bool,

    period: u16,
    timer: u16,
    repeat: bool,
    timer_on: bool,
    timer_irq: bool,

    enable: bool,
    power: bool,
    changing: bool,
    ready: bool,
    scan: bool,
    rewinding: bool,
    scanning: bool,
    reading: bool,
    write_crc: bool,
    clear_crc: bool,
    disk_on: bool,
    disk_irq: bool,
    available: bool,
    gap: bool,
    completed: bool,
    counter: u32,
    offset: u32,
    data: u8,
    crc: u16,
}
persist!(Fds {
    sides, inserted, irq, period, timer, repeat, timer_on, timer_irq, enable, power, changing, ready, scan, rewinding,
    scanning, reading, write_crc, clear_crc, disk_on, disk_irq, available, gap, completed, counter, offset, data, crc,
});

impl Fds {
    pub fn new(sides: Vec<Vec<u8>>) -> Self {
        Self { sides, ..Self::default() }
    }
    pub fn power(&mut self) {
        *self = Self { sides: std::mem::take(&mut self.sides), inserted: self.inserted, dirty: self.dirty, ..Self::default() };
    }
    /// Éjecte puis insère une autre face ; le jeu doit remarquer l'absence de disquette.
    pub fn insert(&mut self, side: u8) {
        if side != self.inserted && (side as usize) < self.sides.len() {
            (self.inserted, self.changing, self.counter) = (side, true, 0);
        }
    }

    pub fn eject(&mut self) {
        (self.changing, self.counter) = (true, 0);
    }

    fn poll(&mut self) {
        self.irq = self.timer_on && self.timer_irq || self.disk_on && self.disk_irq;
    }

    pub fn clock(&mut self) {
        self.drive();
        if !self.enable || !self.timer_on {
            return;
        }
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer_irq = true;
        self.poll();
        if self.repeat {
            self.timer = self.period;
        }
        self.timer_on &= self.repeat;
    }

    fn drive(&mut self) {
        let mut after = |n: u32| {
            self.counter += 1;
            let done = self.counter >= n;
            if done {
                self.counter = 0;
            }
            done
        };
        if self.changing {
            if after(960_000) {
                self.changing = false;
            }
        } else if !self.power {
        } else if !self.ready {
            if after(1600) {
                (self.ready, self.rewinding, self.scanning) = (true, true, false);
            }
        } else if self.rewinding {
            if self.offset > 0 && after(16) {
                self.offset -= 1;
            }
            if self.offset == 0 {
                (self.rewinding, self.completed, self.scanning) = (false, false, self.scan);
            }
        } else if self.scanning && after(160) {
            if self.reading { self.read_disk() } else { self.write_disk() }
            if self.offset as usize >= self.sides[self.inserted as usize].len() {
                (self.rewinding, self.scanning, self.completed) = (true, false, true);
            }
        }
    }
    fn read_disk(&mut self) {
        self.data = self.sides[self.inserted as usize][self.offset as usize];
        self.offset += 1;
        if self.clear_crc {
            self.gap = true;
            return;
        }
        if self.gap {
            self.gap = self.data & 0x80 == 0;
        } else {
            self.disk_irq = true;
            // Le bit « octet prêt » suit l'interruption.
            self.available = true;
            self.poll();
        }
        if !self.gap {
            self.crc = crc(self.crc, self.data);
        }
    }
    fn write_disk(&mut self) {
        let v = if self.clear_crc {
            self.crc = 0;
            0
        } else if self.write_crc {
            let v = self.crc as u8;
            self.crc >>= 8;
            v
        } else {
            self.crc = crc(self.crc, self.data);
            self.data
        };
        self.sides[self.inserted as usize][self.offset as usize] = v;
        self.offset += 1;
        self.dirty = true;
        if !self.clear_crc {
            (self.available, self.disk_irq) = (true, true);
            self.poll();
        }
    }

    pub fn read(&mut self, a: u16, open: u8) -> u8 {
        let bit = |b: bool, n: u8| (b as u8) << n;
        match a {
            0x4030 => {
                let v = open & 0x2C | bit(self.timer_irq, 0) | bit(self.disk_irq, 1) | bit(self.crc != 0, 4) | bit(self.completed, 6) | bit(self.available, 7);
                (self.timer_irq, self.disk_irq) = (false, false);
                self.poll();
                v
            }
            0x4031 => {
                (self.disk_irq, self.available) = (false, false);
                self.poll();
                self.data
            }
            0x4032 => {
                self.polled = !self.scanning;
                open & 0xB8 | bit(self.changing, 0) | bit(!self.scan || !self.scanning, 1) | bit(self.changing, 2) | 0x40
            }
            0x4033 => open | 0x80,
            _ => open,
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        let on = |b: u8| v >> b & 1 != 0;
        match a {
            0x4020 => self.period = self.period & 0xFF00 | v as u16,
            0x4021 => self.period = self.period & 0xFF | (v as u16) << 8,
            0x4022 if self.enable => {
                (self.repeat, self.timer_on) = (on(0), on(1));
                if self.timer_on { self.timer = self.period } else { self.timer_irq = false }
                self.poll();
            }
            0x4023 => {
                self.enable = on(0);
                self.timer_irq &= self.enable;
                self.poll();
            }
            0x4024 | 0x4025 => {
                self.disk_irq = false;
                self.poll();
                if !self.enable {
                    return;
                }
                if a == 0x4024 {
                    (self.data, self.available) = (v, false);
                    return;
                }
                if !self.power && on(0) {
                    self.ready = false;
                }
                if !self.write_crc && on(4) && !on(2) {
                    self.crc = crc(crc(self.crc, 0), 0);
                }
                (self.power, self.scan, self.reading) = (on(0), !on(1), on(2));
                (self.write_crc, self.clear_crc, self.disk_on) = (on(4), !on(6), on(7));
                self.rewinding &= self.power;
                if self.clear_crc {
                    self.crc = 0;
                }
                self.poll();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_check_to_zero() {
        let mut side = vec![0; 200];
        side[0] = 1;
        side[56] = 2;
        let out = expand(&side);
        let block = &out[28300 / 8..][..1 + 56 + 2];
        assert_eq!(block[0], 0x80);
        assert_eq!(block.iter().fold(0, |c, b| crc(c, *b)), 0);
        assert_eq!(out.len(), SIDE);
    }
}
